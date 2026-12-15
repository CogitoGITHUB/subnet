use std::sync::{Mutex, MutexGuard};

/// Identifier for the start of a block.
pub type BlockStart = usize;

/// Result shape of a block-view command.
pub type CommandResult = (bool, &'static str);

/// The operations a command needs from the surrounding editor session.
pub trait Session {
    fn set_layer(&mut self, layer: &str);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinPlacement {
    Top,
    Bottom,
}

impl PinPlacement {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    pub start: BlockStart,
    pub placement: PinPlacement,
    pub hidden: bool,
    pub keep_in_focus: bool,
}

impl Pin {
    pub const fn new(
        start: BlockStart,
        placement: PinPlacement,
        hidden: bool,
        keep_in_focus: bool,
    ) -> Self {
        Self {
            start,
            placement,
            hidden,
            keep_in_focus,
        }
    }
}

pub static PINS: Mutex<Option<Vec<Pin>>> = Mutex::new(None);
pub static PIN_SEL: Mutex<usize> = Mutex::new(0);
pub static CUR_START: Mutex<Option<BlockStart>> = Mutex::new(None);
pub static FIRST_START: Mutex<Option<BlockStart>> = Mutex::new(None);

fn lock<T>(mutex: &'static Mutex<T>) -> MutexGuard<'static, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn pins_snapshot() -> Option<Vec<Pin>> {
    (*lock(&PINS)).clone()
}

pub fn set_pins(value: Option<Vec<Pin>>) {
    *lock(&PINS) = value;
}

pub fn pin_sel() -> usize {
    *lock(&PIN_SEL)
}

pub fn set_pin_sel(value: usize) {
    *lock(&PIN_SEL) = value;
}

pub fn cur_start() -> Option<BlockStart> {
    (*lock(&CUR_START)).clone()
}

pub fn set_cur_start(value: Option<BlockStart>) {
    *lock(&CUR_START) = value;
}

pub fn first_start() -> Option<BlockStart> {
    (*lock(&FIRST_START)).clone()
}

pub fn set_first_start(value: Option<BlockStart>) {
    *lock(&FIRST_START) = value;
}

pub fn pins_now() -> Vec<Pin> {
    let first_start = (*lock(&FIRST_START)).clone();
    let mut pins = lock(&PINS);

    if pins.is_none() {
        *pins = Some(match first_start {
            Some(start) => vec![Pin::new(start, PinPlacement::Top, false, true)],
            None => Vec::new(),
        });
    }

    pins.as_ref().cloned().unwrap_or_default()
}

pub fn pin_update<F>(f: F)
where
    F: FnOnce(Pin) -> Pin,
{
    let _ = pins_now();
    let selected = *lock(&PIN_SEL);
    let mut pins = lock(&PINS);

    if let Some(pins) = pins.as_mut() {
        if selected < pins.len() {
            let pin = pins.remove(selected);
            pins.insert(selected, f(pin));
        }
    }
}

pub fn blockview_command_pin_mode(
    session: &mut dyn Session,
    _words: &[String],
) -> CommandResult {
    let _ = pins_now();
    session.set_layer("pin");
    (true, "layer: pin")
}

pub fn blockview_command_pin_add(
    _session: &mut dyn Session,
    _words: &[String],
) -> CommandResult {
    let all = pins_now();
    let cur_start = cur_start();

    let Some(cur_start) = cur_start else {
        return (true, "pin: no block");
    };

    if all.iter().any(|pin| pin.start == cur_start) {
        return (true, "pin: already pinned");
    }

    lock(&PINS)
        .get_or_insert_with(Vec::new)
        .push(Pin::new(cur_start, PinPlacement::Top, false, false));
    *lock(&PIN_SEL) = all.len();

    (true, "pin: added")
}

pub fn blockview_command_pin_delete(
    _session: &mut dyn Session,
    _words: &[String],
) -> CommandResult {
    let all = pins_now();

    if all.is_empty() {
        return (true, "pin: none");
    }

    let selected = *lock(&PIN_SEL);
    let index = selected.min(all.len() - 1);

    let new_len = {
        let mut pins = lock(&PINS);
        match pins.as_mut() {
            Some(pins) => {
                if index < pins.len() {
                    pins.remove(index);
                }
                pins.len()
            }
            None => 0,
        }
    };

    *lock(&PIN_SEL) = index.min(new_len.saturating_sub(1));

    (true, "pin: deleted")
}

pub fn blockview_command_pin_next(
    _session: &mut dyn Session,
    _words: &[String],
) -> CommandResult {
    let count = pins_now().len();

    if count > 0 {
        let mut selected = lock(&PIN_SEL);
        *selected = (*selected % count + 1) % count;
    }

    (true, "pin: next")
}

pub fn blockview_command_pin_prev(
    _session: &mut dyn Session,
    _words: &[String],
) -> CommandResult {
    let count = pins_now().len();

    if count > 0 {
        let mut selected = lock(&PIN_SEL);
        *selected = (*selected % count + count - 1) % count;
    }

    (true, "pin: previous")
}

pub fn blockview_command_pin_top(
    _session: &mut dyn Session,
    _words: &[String],
) -> CommandResult {
    pin_update(|pin| Pin {
        placement: PinPlacement::Top,
        ..pin
    });
    (true, "pin: top")
}

pub fn blockview_command_pin_bottom(
    _session: &mut dyn Session,
    _words: &[String],
) -> CommandResult {
    pin_update(|pin| Pin {
        placement: PinPlacement::Bottom,
        ..pin
    });
    (true, "pin: bottom")
}

pub fn blockview_command_pin_hide(
    _session: &mut dyn Session,
    _words: &[String],
) -> CommandResult {
    pin_update(|pin| Pin {
        hidden: !pin.hidden,
        ..pin
    });
    (true, "pin: hide toggled")
}

pub fn blockview_command_pin_keep(
    _session: &mut dyn Session,
    _words: &[String],
) -> CommandResult {
    pin_update(|pin| Pin {
        keep_in_focus: !pin.keep_in_focus,
        ..pin
    });
    (true, "pin: keep in focus toggled")
}

pub fn pin_swap(a: usize, b: usize) {
    let _ = pins_now();

    let swapped = {
        let mut pins = lock(&PINS);
        match pins.as_mut() {
            Some(pins) if a < pins.len() && b < pins.len() => {
                pins.swap(a, b);
                true
            }
            _ => false,
        }
    };

    if swapped {
        *lock(&PIN_SEL) = b;
    }
}

pub fn blockview_command_pin_earlier(
    _session: &mut dyn Session,
    _words: &[String],
) -> CommandResult {
    let selected = *lock(&PIN_SEL);
    if selected > 0 {
        pin_swap(selected, selected - 1);
    }
    (true, "pin: earlier")
}

pub fn blockview_command_pin_later(
    _session: &mut dyn Session,
    _words: &[String],
) -> CommandResult {
    let selected = *lock(&PIN_SEL);
    if let Some(next) = selected.checked_add(1) {
        pin_swap(selected, next);
    }
    (true, "pin: later")
}
