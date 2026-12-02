//! Which processes are playing or recording audio or video right now, so
//! Depth never puts a call, a music player or a camera app to sleep.
//!
//! With the `screencast` feature (it already links PipeWire) a small thread
//! watches the PipeWire graph: every stream node of class
//! `Stream/Output/Audio`, `Stream/Input/Audio` or `Stream/Input/Video` in
//! state `running` counts, keyed by its `application.process.id`. The thread
//! sends plain pid chains (the stream's pid, then its parents) back over a
//! calloop channel; no `Tide` value crosses into it. Without the feature,
//! or while PipeWire is unreachable, the list stays empty and Depth falls
//! back to its other busy signals.

use std::collections::HashSet;

/// Media activity as seen by the compositor thread.
#[derive(Default)]
pub struct MediaActivity {
    /// One entry per running stream: its pid followed by its ancestors.
    chains: Vec<Vec<i32>>,
    #[cfg(feature = "screencast")]
    watcher: Option<watch::Watcher>,
    /// No new connection attempt before this instant after a failure.
    #[cfg(feature = "screencast")]
    retry_at: Option<std::time::Instant>,
    #[cfg(feature = "screencast")]
    warned: bool,
}

impl MediaActivity {
    #[cfg(test)]
    pub fn set_chains(&mut self, chains: Vec<Vec<i32>>) {
        self.chains = chains;
    }

    pub fn is_empty(&self) -> bool {
        self.chains.is_empty()
    }

    /// Running streams seen, for `tidectl depth`.
    pub fn stream_count(&self) -> usize {
        self.chains.len()
    }

    /// The window pids that own a running stream. A stream belongs to the
    /// nearest process in its chain that has a window, so a Chromium audio
    /// helper marks the browser, while a terminal that launched a player
    /// with its own window stays free.
    pub fn busy_pids(&self, window_pids: &HashSet<i32>) -> HashSet<i32> {
        self.chains
            .iter()
            .filter_map(|chain| chain.iter().find(|pid| window_pids.contains(pid)))
            .copied()
            .collect()
    }
}

#[cfg(feature = "screencast")]
impl crate::state::Tide {
    /// Starts the watcher while Depth is on and stops it when Depth is off.
    /// Cheap when nothing changes; runs from the Depth tick.
    pub(crate) fn sync_media_watch(&mut self, wanted: bool) {
        let media = &mut self.render.windows.depth_media;
        if !wanted {
            if let Some(watcher) = media.watcher.take() {
                watcher.stop(&self.loop_handle);
            }
            media.chains.clear();
            media.retry_at = None;
            return;
        }
        // Tests drive the activity list directly; never touch a real graph.
        if cfg!(test) || media.watcher.is_some() {
            return;
        }
        if media
            .retry_at
            .is_some_and(|at| std::time::Instant::now() < at)
        {
            return;
        }
        media.watcher = watch::Watcher::spawn(&self.loop_handle);
    }

    fn media_watch_message(&mut self, message: watch::Message) {
        let media = &mut self.render.windows.depth_media;
        match message {
            watch::Message::Chains(chains) => media.chains = chains,
            watch::Message::Unavailable(reason) => {
                if !media.warned {
                    media.warned = true;
                    tracing::warn!(
                        %reason,
                        "PipeWire unavailable; Depth cannot see audio or camera use and will retry"
                    );
                }
                if let Some(watcher) = media.watcher.take() {
                    watcher.stop(&self.loop_handle);
                }
                media.chains.clear();
                media.retry_at =
                    Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
            }
        }
    }
}

#[cfg(not(feature = "screencast"))]
impl crate::state::Tide {
    pub(crate) fn sync_media_watch(&mut self, _wanted: bool) {}
}

#[cfg(feature = "screencast")]
mod watch {
    use std::{
        cell::{Cell, RefCell},
        collections::{BTreeSet, HashMap},
        rc::Rc,
        sync::mpsc,
        time::Duration,
    };

    use pipewire as pw;
    use smithay::reexports::calloop::{channel, LoopHandle, RegistrationToken};

    use crate::state::Tide;

    const CLASSES: [&str; 3] = [
        "Stream/Output/Audio",
        "Stream/Input/Audio",
        "Stream/Input/Video",
    ];

    pub(super) enum Message {
        Chains(Vec<Vec<i32>>),
        Unavailable(String),
    }

    pub(super) struct Watcher {
        stop: mpsc::Sender<()>,
        token: RegistrationToken,
    }

    impl Watcher {
        pub(super) fn spawn(loop_handle: &LoopHandle<'static, Tide>) -> Option<Self> {
            let (sender, source) = channel::channel();
            let token = loop_handle
                .insert_source(source, |event, _, state: &mut Tide| match event {
                    channel::Event::Msg(message) => state.media_watch_message(message),
                    channel::Event::Closed => state
                        .media_watch_message(Message::Unavailable("watcher thread ended".into())),
                })
                .ok()?;
            let (stop, stop_rx) = mpsc::channel();
            let spawned = std::thread::Builder::new()
                .name("depth-media-watch".into())
                .spawn(move || {
                    if let Err(reason) = run(&sender, &stop_rx) {
                        let _ = sender.send(Message::Unavailable(reason));
                    }
                });
            if spawned.is_err() {
                loop_handle.remove(token);
                return None;
            }
            Some(Self { stop, token })
        }

        /// Ends the thread at its next loop turn (at most 250ms) without
        /// waiting for it on the compositor thread.
        pub(super) fn stop(self, loop_handle: &LoopHandle<'static, Tide>) {
            let _ = self.stop.send(());
            loop_handle.remove(self.token);
        }
    }

    /// For one running stream node: its self-reported `application.process.id`
    /// and its PipeWire `client.id`; `None` while idle.
    type StreamIds = (Option<i32>, Option<u32>);
    type Nodes = Rc<RefCell<HashMap<u32, Option<StreamIds>>>>;
    /// Kernel-verified `pipewire.sec.pid` per PipeWire `Client` global id,
    /// used alongside `application.process.id` so sandboxed apps (Flatpak)
    /// resolve to their host pid too.
    type Clients = Rc<RefCell<HashMap<u32, i32>>>;

    fn running_pids(
        nodes: &HashMap<u32, Option<StreamIds>>,
        clients: &HashMap<u32, i32>,
    ) -> BTreeSet<i32> {
        let mut pids = BTreeSet::new();
        for &(app_pid, client_id) in nodes.values().flatten() {
            if let Some(pid) = app_pid.filter(|&pid| pid > 1) {
                pids.insert(pid);
            }
            if let Some(pid) = client_id
                .and_then(|id| clients.get(&id).copied())
                .filter(|&pid| pid > 1)
            {
                pids.insert(pid);
            }
        }
        pids
    }

    /// Only a broken pipe on the PipeWire core object (id 0) means the daemon
    /// connection itself died; per-object errors such as `-ENOENT` from a
    /// racing `registry.bind` are routine and must not tear down the watcher.
    fn is_fatal_core_error(id: u32, res: i32) -> bool {
        id == pw::core::PW_ID_CORE && res == -libc::EPIPE
    }

    fn run(sender: &channel::Sender<Message>, stop: &mpsc::Receiver<()>) -> Result<(), String> {
        pw::init();
        let mainloop = pw::main_loop::MainLoopRc::new(None).map_err(|e| e.to_string())?;
        let context = pw::context::ContextRc::new(&mainloop, None).map_err(|e| e.to_string())?;
        let core = context.connect_rc(None).map_err(|e| e.to_string())?;
        let registry = core.get_registry_rc().map_err(|e| e.to_string())?;

        let lost = Rc::new(Cell::new(false));
        let lost_for_core = lost.clone();
        let _core_listener = core
            .add_listener_local()
            .error(move |id, _seq, res, message| {
                tracing::debug!(id, res, message, "PipeWire core error");
                if is_fatal_core_error(id, res) {
                    lost_for_core.set(true);
                }
            })
            .register();

        let nodes: Nodes = Rc::default();
        let clients: Clients = Rc::default();
        // Bound proxies and their listeners live exactly as long as the global.
        let proxies: Rc<RefCell<HashMap<u32, (pw::node::Node, pw::node::NodeListener)>>> =
            Rc::default();
        let registry_weak = registry.downgrade();
        let nodes_for_global = nodes.clone();
        let clients_for_global = clients.clone();
        let proxies_for_global = proxies.clone();
        let nodes_for_remove = nodes.clone();
        let clients_for_remove = clients.clone();
        let proxies_for_remove = proxies.clone();
        let _registry_listener = registry
            .add_listener_local()
            .global(move |global| {
                if global.type_ == pw::types::ObjectType::Client {
                    if let Some(pid) = global
                        .props
                        .and_then(|props| props.get("pipewire.sec.pid"))
                        .and_then(|pid| pid.parse::<i32>().ok())
                    {
                        if let Ok(mut clients) = clients_for_global.try_borrow_mut() {
                            clients.insert(global.id, pid);
                        }
                    }
                    return;
                }
                if global.type_ != pw::types::ObjectType::Node
                    || !global
                        .props
                        .and_then(|props| props.get("media.class"))
                        .is_some_and(|class| CLASSES.contains(&class))
                {
                    return;
                }
                let Some(registry) = registry_weak.upgrade() else {
                    return;
                };
                let Ok(node) = registry.bind::<pw::node::Node, _>(global) else {
                    return;
                };
                let id = global.id;
                let nodes = nodes_for_global.clone();
                let listener = node
                    .add_listener_local()
                    .info(move |info| {
                        let running = matches!(info.state(), pw::node::NodeState::Running);
                        let props = info.props();
                        let app_pid = props
                            .and_then(|props| props.get("application.process.id"))
                            .and_then(|pid| pid.parse::<i32>().ok());
                        let client_id = props
                            .and_then(|props| props.get("client.id"))
                            .and_then(|cid| cid.parse::<u32>().ok());
                        if let Ok(mut nodes) = nodes.try_borrow_mut() {
                            nodes.insert(id, running.then_some((app_pid, client_id)));
                        }
                    })
                    .register();
                proxies_for_global.borrow_mut().insert(id, (node, listener));
            })
            .global_remove(move |id| {
                if let Ok(mut clients) = clients_for_remove.try_borrow_mut() {
                    clients.remove(&id);
                }
                if let Ok(mut nodes) = nodes_for_remove.try_borrow_mut() {
                    nodes.remove(&id);
                }
                if let Ok(mut proxies) = proxies_for_remove.try_borrow_mut() {
                    proxies.remove(&id);
                }
            })
            .register();

        let mut sent: Option<BTreeSet<i32>> = None;
        loop {
            match stop.try_recv() {
                Ok(()) | Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                Err(mpsc::TryRecvError::Empty) => {}
            }
            let timeout = pw::loop_::Timeout::Finite(Duration::from_millis(250));
            if mainloop.loop_().iterate(timeout) < 0 || lost.get() {
                return Err("PipeWire connection lost".into());
            }
            let running = running_pids(&nodes.borrow(), &clients.borrow());
            if sent.as_ref() != Some(&running) {
                let chains = running.iter().map(|pid| ancestor_chain(*pid)).collect();
                if sender.send(Message::Chains(chains)).is_err() {
                    return Ok(());
                }
                sent = Some(running);
            }
        }
    }

    /// `pid` followed by its parents, read from `/proc/<pid>/stat`.
    fn ancestor_chain(pid: i32) -> Vec<i32> {
        let mut chain = vec![pid];
        let mut current = pid;
        while chain.len() < 32 {
            let Some(parent) = std::fs::read_to_string(format!("/proc/{current}/stat"))
                .ok()
                .as_deref()
                .and_then(parent_pid)
            else {
                break;
            };
            if parent <= 1 || chain.contains(&parent) {
                break;
            }
            chain.push(parent);
            current = parent;
        }
        chain
    }

    /// The fourth field of `/proc/<pid>/stat`, after the parenthesized
    /// command name (which may itself contain spaces or parentheses).
    pub(super) fn parent_pid(stat: &str) -> Option<i32> {
        stat.rsplit_once(')')?
            .1
            .split_whitespace()
            .nth(1)?
            .parse()
            .ok()
    }

    #[cfg(test)]
    mod tests {
        use std::collections::{BTreeSet, HashMap};

        #[test]
        fn parent_pid_survives_odd_command_names() {
            assert_eq!(super::parent_pid("42 (a) b) S 7 42 42"), Some(7));
            assert_eq!(super::parent_pid("42 (kitty) S 1 42"), Some(1));
            assert_eq!(super::parent_pid("garbage"), None);
        }

        #[test]
        fn running_pids_collects_both_app_and_client_sec_pids() {
            let clients: HashMap<u32, i32> = [(10, 4200), (11, 5100)].into_iter().collect();
            let nodes: HashMap<u32, Option<super::StreamIds>> = [
                // Sandboxed app: app pid is namespace-local, client sec pid is host pid.
                (1, Some((Some(2), Some(10)))),
                // PipeWire-Pulse app: app pid is the real player, client sec pid is pulse.
                (2, Some((Some(6300), Some(11)))),
                // Idle node is ignored.
                (3, None),
                // PID 1 is ignored.
                (4, Some((Some(1), None))),
            ]
            .into_iter()
            .collect();
            assert_eq!(
                super::running_pids(&nodes, &clients),
                BTreeSet::from([2, 4200, 5100, 6300])
            );
        }

        #[test]
        fn fatal_core_error_matches_only_core_epipe() {
            assert!(super::is_fatal_core_error(0, -32));
            assert!(!super::is_fatal_core_error(57, -2));
            assert!(!super::is_fatal_core_error(0, -2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_marks_the_nearest_window_owner_only() {
        let mut media = MediaActivity::default();
        // Browser 100 with an audio helper 101; a CLI player 300 run from
        // terminal 200; a stream from a process with no window at all.
        media.set_chains(vec![vec![101, 100, 50], vec![300, 200, 50], vec![900, 1]]);
        let windows: HashSet<i32> = [100, 200, 50].into_iter().collect();
        let busy = media.busy_pids(&windows);
        assert_eq!(busy, [100, 200].into_iter().collect());
    }

    #[test]
    fn busy_pids_picks_the_nearest_window_ancestor() {
        let mut media = MediaActivity::default();
        media.set_chains(vec![vec![10, 20, 30]]);
        assert_eq!(
            media.busy_pids(&[20].into_iter().collect()),
            [20].into_iter().collect()
        );

        // The first chain entry with a window wins over later ancestors.
        media.set_chains(vec![vec![10, 20]]);
        assert_eq!(
            media.busy_pids(&[10, 20].into_iter().collect()),
            [10].into_iter().collect()
        );

        // No window in the chain marks nothing, as does an empty window set.
        media.set_chains(vec![vec![10, 20]]);
        assert!(media.busy_pids(&HashSet::new()).is_empty());
        assert!(media.busy_pids(&[99].into_iter().collect()).is_empty());
    }

    #[test]
    fn busy_pids_dedupes_streams_in_one_process() {
        let mut media = MediaActivity::default();
        // Two audio helpers of one browser mark that browser once.
        media.set_chains(vec![vec![101, 100], vec![102, 100]]);
        assert_eq!(
            media.busy_pids(&[100].into_iter().collect()),
            [100].into_iter().collect()
        );

        // Empty chains and duplicated pids add nothing.
        media.set_chains(vec![Vec::new(), vec![20, 20, 30]]);
        assert_eq!(
            media.busy_pids(&[20].into_iter().collect()),
            [20].into_iter().collect()
        );
    }

    #[test]
    fn stream_count_counts_every_chain_including_empty_ones() {
        let mut media = MediaActivity::default();
        assert!(media.is_empty());
        assert_eq!(media.stream_count(), 0);
        media.set_chains(vec![Vec::new(), vec![10]]);
        assert!(!media.is_empty());
        assert_eq!(media.stream_count(), 2);
        // Setting chains replaces the previous list.
        media.set_chains(Vec::new());
        assert!(media.is_empty());
        assert_eq!(media.stream_count(), 0);
    }
}
