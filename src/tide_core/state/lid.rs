use super::Tide;

impl Tide {
    pub(crate) fn refresh_lid_outputs(&mut self) {
        if !self.has_output_backend() {
            return;
        }
        self.begin_output_batch();
        if self.with_output_backend(|backend, state| backend.reconcile_lid_outputs(state))
            == Some(true)
        {
            self.output_layout_changed();
        }
        self.end_output_batch();
    }
}
