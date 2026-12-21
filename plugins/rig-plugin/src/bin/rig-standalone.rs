//! A desktop window around the plugin (editor and a chosen audio backend) for trying the editor without
//! a DAW and for the screenshot test. `--backend dummy` needs no sound card.
fn main() {
    nih_plug::wrapper::standalone::nih_export_standalone::<rig_plugin::RigPlugin>();
}
