use crate::sfu::room::RoomSender;

#[derive(Clone)]
pub struct SfuState {
    pub room: RoomSender,
}
