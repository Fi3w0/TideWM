use super::ScrollState;

impl ScrollState {
    pub(super) fn forget_opened_strip(&mut self, output: &str, workspace: u32) {
        self.opened
            .take_if(|opened| opened.strip.0 == output && opened.strip.1 == workspace);
    }

    pub(crate) fn forget_strip(&mut self, output: &str, workspace: u32) {
        self.forget_opened_strip(output, workspace);
        let key = (output.to_string(), workspace);
        self.offsets.remove(&key);
        self.float_offsets.remove(&key);
        self.margins.remove(&key);
    }

    /// Move one independent strip's remembered view. Sectioned workspaces
    /// share an output-wide key and are handled by their caller instead.
    pub(crate) fn move_strip(&mut self, from: &str, workspace: u32, to: &str, target: u32) {
        self.forget_opened_strip(from, workspace);
        self.forget_opened_strip(to, target);
        let source = (from.to_string(), workspace);
        let destination = (to.to_string(), target);
        let offset = self.offsets.remove(&source);
        let float_offset = self.float_offsets.remove(&source);
        let margins = self.margins.remove(&source);
        self.offsets.remove(&destination);
        self.float_offsets.remove(&destination);
        self.margins.remove(&destination);
        if let Some(offset) = offset {
            self.offsets.insert(destination.clone(), offset);
        }
        if let Some(offset) = float_offset {
            self.float_offsets.insert(destination.clone(), offset);
        }
        if margins {
            self.margins.insert(destination);
        }
    }

    /// Swap two independent strips' remembered views on the same output.
    pub(crate) fn swap_strips(&mut self, output: &str, ws_a: u32, ws_b: u32) {
        if ws_a == ws_b {
            return;
        }
        if let Some(opened) = &mut self.opened {
            if opened.strip.0 == output {
                if opened.strip.1 == ws_a {
                    opened.strip.1 = ws_b;
                } else if opened.strip.1 == ws_b {
                    opened.strip.1 = ws_a;
                }
            }
        }
        let key_a = (output.to_string(), ws_a);
        let key_b = (output.to_string(), ws_b);
        swap_map_entries(&mut self.offsets, &key_a, &key_b);
        swap_map_entries(&mut self.float_offsets, &key_a, &key_b);
        let has_a = self.margins.remove(&key_a);
        let has_b = self.margins.remove(&key_b);
        if has_b {
            self.margins.insert(key_a);
        }
        if has_a {
            self.margins.insert(key_b);
        }
    }
}

fn swap_map_entries<K: Eq + std::hash::Hash + Clone, V>(
    map: &mut std::collections::HashMap<K, V>,
    a: &K,
    b: &K,
) {
    let val_a = map.remove(a);
    let val_b = map.remove(b);
    if let Some(v) = val_b {
        map.insert(a.clone(), v);
    }
    if let Some(v) = val_a {
        map.insert(b.clone(), v);
    }
}
