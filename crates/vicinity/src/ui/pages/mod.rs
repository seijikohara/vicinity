//! The pages of the window.

mod devices;
mod diagnosis;
mod interfaces;
mod wifi;

pub use devices::DevicesPage;
pub use diagnosis::{DiagnosisPage, health_icon, problem_text};
pub use interfaces::InterfacesPage;
pub use wifi::WifiPage;
