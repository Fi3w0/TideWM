//! Which processes are playing or recording audio or video right now, so
//! Depth never puts a call, a music player or a camera app to sleep.
//!
//! With the `screencast` feature (it already links PipeWire) a small thread
//! watches the PipeWire graph: every stream node of class
//! `Stream/Output/Audio`, `Stream/Input/Audio` or `Stream/Input/Video` in
//! state `running` counts, keyed by its `application.process.id`. The thread
//! sends plain pid chains (the stream's pid, then its parents) back over a
//! calloop channel; no `Smallvil` value crosses into it. Without the feature,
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
impl crate::state::Smallvil {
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
impl crate::state::Smallvil {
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

    use crate::state::Smallvil;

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
        pub(super) fn spawn(loop_handle: &LoopHandle<'static, Smallvil>) -> Option<Self> {
            let (sender, source) = channel::channel();
            let token = loop_handle
                .insert_source(source, |event, _, state: &mut Smallvil| {
                    if let channel::Event::Msg(message) = event {
                        state.media_watch_message(message);
                    }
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
        pub(super) fn stop(self, loop_handle: &LoopHandle<'static, Smallvil>) {
            let _ = self.stop.send(());
            loop_handle.remove(self.token);
        }
    }

    /// The pid of one running stream node, `None` while idle or unknown.
    type Nodes = Rc<RefCell<HashMap<u32, Option<i32>>>>;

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
            .error(move |_, _, _, _| lost_for_core.set(true))
            .register();

        let nodes: Nodes = Rc::default();
        // Bound proxies and their listeners live exactly as long as the global.
        let proxies: Rc<RefCell<HashMap<u32, (pw::node::Node, pw::node::NodeListener)>>> =
            Rc::default();
        let registry_weak = registry.downgrade();
        let nodes_for_global = nodes.clone();
        let proxies_for_global = proxies.clone();
        let nodes_for_remove = nodes.clone();
        let proxies_for_remove = proxies.clone();
        let _registry_listener = registry
            .add_listener_local()
            .global(move |global| {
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
                        let pid = info
                            .props()
                            .and_then(|props| props.get("application.process.id"))
                            .and_then(|pid| pid.parse::<i32>().ok());
                        if let Ok(mut nodes) = nodes.try_borrow_mut() {
                            nodes.insert(id, running.then_some(pid).flatten());
                        }
                    })
                    .register();
                proxies_for_global.borrow_mut().insert(id, (node, listener));
            })
            .global_remove(move |id| {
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
            let running: BTreeSet<i32> = nodes.borrow().values().flatten().copied().collect();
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
        #[test]
        fn parent_pid_survives_odd_command_names() {
            assert_eq!(super::parent_pid("42 (a) b) S 7 42 42"), Some(7));
            assert_eq!(super::parent_pid("42 (kitty) S 1 42"), Some(1));
            assert_eq!(super::parent_pid("garbage"), None);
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
}
