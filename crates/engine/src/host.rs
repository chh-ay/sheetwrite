//! What the program around the engine gives it: the time, and code that loads later.

pub(crate) mod clock;
#[cfg(test)]
mod clock_tests;
pub(crate) mod families;
pub(crate) mod stack;

pub use crate::calculate::needed_code::request_code_of;
pub use clock::ChosenClock;
pub use clock::Clock;
pub use clock::ClockConflict;
pub use families::on_family_request;
pub use families::set_resident_families;
pub use families::take_pending_families;
pub use stack::set_family_stack;
