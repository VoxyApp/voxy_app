#[derive(lib_codec::Codec)]
#[codec(mp, flat, transparent)]
#[messagepack(transparent)]
#[repr(transparent)]
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, Hash)]
pub struct Ssrc(pub u32);

impl std::fmt::Display for Ssrc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Ssrc({})", self.0)
    }
}

impl lib_crypto::random::Random for Ssrc {
    fn rand() -> Self {
        Self(lib_crypto::random::random())
    }
}

impl Ssrc {
    pub const fn to_le_bytes(&self) -> [u8; 4] {
        self.0.to_le_bytes()
    }

    pub const fn from_le_bytes(bytes: [u8; 4]) -> Self {
        Self(u32::from_le_bytes(bytes))
    }
}

#[derive(lib_codec::Codec)]
#[codec(mp, flat, transparent)]
#[messagepack(transparent)]
#[repr(transparent)]
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, Hash)]
pub struct Slot(pub u16);

impl Slot {
    pub const fn as_u16(&self) -> u16 {
        self.0
    }

    pub const fn to_le_bytes(&self) -> [u8; 2] {
        self.0.to_le_bytes()
    }

    pub const fn from_le_bytes(bytes: [u8; 2]) -> Self {
        Self(u16::from_le_bytes(bytes))
    }
}

impl From<u16> for Slot {
    fn from(id: u16) -> Self {
        Self(id)
    }
}

impl From<Slot> for u16 {
    fn from(slot: Slot) -> Self {
        slot.0
    }
}

impl std::fmt::Display for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Slot({})", self.0)
    }
}

#[derive(lib_codec::Codec)]
#[codec(mp, flat)]
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, Hash)]
pub struct Identity(pub Ssrc, pub Slot);

impl Identity {
    pub const SIZE: usize = 6;

    pub const fn to_le_bytes(&self) -> [u8; Self::SIZE] {
        let ssrc_bytes = self.0.to_le_bytes();
        let slot_bytes = self.1.to_le_bytes();

        [
            ssrc_bytes[0],
            ssrc_bytes[1],
            ssrc_bytes[2],
            ssrc_bytes[3],
            slot_bytes[0],
            slot_bytes[1],
        ]
    }

    pub const fn from_le_bytes(bytes: [u8; Self::SIZE]) -> Self {
        let ssrc = Ssrc::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let slot = Slot::from_le_bytes([bytes[4], bytes[5]]);

        Self(ssrc, slot)
    }

    pub const fn try_from_slice(slice: &[u8]) -> Option<Self> {
        if slice.len() < Self::SIZE {
            return None;
        }

        Some(Self::from_le_bytes([
            slice[0], slice[1], slice[2], slice[3], slice[4], slice[5],
        ]))
    }

    pub const fn ssrc(&self) -> Ssrc {
        self.0
    }

    pub const fn slot(&self) -> Slot {
        self.1
    }

    pub const fn with_slot(mut self, slot: Slot) -> Self {
        self.1 = slot;
        self
    }

    pub const fn with_ssrc(mut self, ssrc: Ssrc) -> Self {
        self.0 = ssrc;
        self
    }
}

impl std::fmt::Display for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Identity(ssrc: {}, slot: {})",
            self.ssrc().0,
            self.slot().0
        )
    }
}
