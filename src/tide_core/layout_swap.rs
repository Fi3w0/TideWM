use super::{index_tree_owners, Layouts};

impl Layouts {
    /// Move a complete tree into an empty slot, retaining its split shape
    /// and per-window Scroll metadata. Slot selection also accounts for
    /// floating/deck residents in the compositor before calling here.
    pub(crate) fn move_workspace_to(
        &mut self,
        from: &str,
        workspace: u32,
        to: &str,
        target: u32,
    ) -> bool {
        if from == to || self.window_count(to, target) != 0 {
            return false;
        }
        let source = (from.to_string(), workspace);
        let destination = (to.to_string(), target);
        let algorithm = self.algorithm(from, workspace);
        let explicit_algorithm = self.algorithms.remove(&source);
        let ratio = self.master_ratio.remove(&source);
        let cascade = self.cascade_state.remove(&source);
        self.cascade_state.remove(&destination);
        self.trees.remove(&destination);
        if let Some(tree) = self.trees.remove(&source).filter(|tree| !tree.is_empty()) {
            index_tree_owners(&mut self.owners, to, target, &tree);
            self.trees.insert(destination.clone(), tree);
        }
        self.algorithms.remove(&destination);
        self.master_ratio.remove(&destination);
        let inherited_target = self
            .workspace_algorithm_overrides
            .get(&target)
            .copied()
            .unwrap_or(self.default_algorithm);
        if explicit_algorithm.is_some() || algorithm != inherited_target {
            self.algorithms.insert(destination.clone(), algorithm);
        }
        if let Some(ratio) = ratio {
            self.master_ratio.insert(destination.clone(), ratio);
        }
        if let Some(cascade) = cascade {
            self.cascade_state.insert(destination, cascade);
        }
        if self.scroll_key(workspace) != 0 && self.scroll_key(target) != 0 {
            self.scroll.move_strip(from, workspace, to, target);
        }
        self.bump_topology_revision();
        true
    }

    /// Swap two workspaces on the same output: trees, owners, effective layout
    /// algorithms, master ratios, cascade states, and independent Scroll views
    /// trade places without materializing empty trees.
    pub(crate) fn swap_workspaces_on_output(&mut self, output: &str, ws_a: u32, ws_b: u32) {
        if ws_a == ws_b {
            return;
        }
        let key_a = (output.to_string(), ws_a);
        let key_b = (output.to_string(), ws_b);

        let algo_a = self.algorithm(output, ws_a);
        let algo_b = self.algorithm(output, ws_b);
        let explicit_a = self.algorithms.remove(&key_a);
        let explicit_b = self.algorithms.remove(&key_b);
        let inherited_a = self
            .workspace_algorithm_overrides
            .get(&ws_a)
            .copied()
            .unwrap_or(self.default_algorithm);
        let inherited_b = self
            .workspace_algorithm_overrides
            .get(&ws_b)
            .copied()
            .unwrap_or(self.default_algorithm);
        if explicit_b.is_some() || algo_b != inherited_a {
            self.algorithms.insert(key_a.clone(), algo_b);
        }
        if explicit_a.is_some() || algo_a != inherited_b {
            self.algorithms.insert(key_b.clone(), algo_a);
        }

        let ratio_a = self.master_ratio.remove(&key_a);
        let ratio_b = self.master_ratio.remove(&key_b);
        if let Some(ratio) = ratio_b {
            self.master_ratio.insert(key_a.clone(), ratio);
        }
        if let Some(ratio) = ratio_a {
            self.master_ratio.insert(key_b.clone(), ratio);
        }

        let cascade_a = self.cascade_state.remove(&key_a);
        let cascade_b = self.cascade_state.remove(&key_b);
        if let Some(cascade) = cascade_b {
            self.cascade_state.insert(key_a.clone(), cascade);
        }
        if let Some(cascade) = cascade_a {
            self.cascade_state.insert(key_b.clone(), cascade);
        }

        let tree_a = self.trees.remove(&key_a).filter(|tree| !tree.is_empty());
        let tree_b = self.trees.remove(&key_b).filter(|tree| !tree.is_empty());
        if let Some(tree) = tree_b {
            index_tree_owners(&mut self.owners, output, ws_a, &tree);
            self.trees.insert(key_a, tree);
        }
        if let Some(tree) = tree_a {
            index_tree_owners(&mut self.owners, output, ws_b, &tree);
            self.trees.insert(key_b, tree);
        }

        if self.scroll_key(ws_a) != 0 && self.scroll_key(ws_b) != 0 {
            self.scroll.swap_strips(output, ws_a, ws_b);
        }
        self.bump_topology_revision();
    }

    /// Drops the remembered active workspace for a disconnected output so a
    /// different monitor later reusing the connector name starts on workspace 1.
    pub(crate) fn clear_active_workspace(&mut self, output: &str) {
        self.active.remove(output);
    }
}
