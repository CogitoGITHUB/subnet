use {
    super::*,
    crate::app::Panel,
    std::str::FromStr,
    termimad::Area,
};

/// Where the stack of panels sits on screen.
///
/// `Left` and `Right` lay the panels out as columns, `Top` and `Bottom`
/// as rows. The side is carried by every `Areas` so a panel keeps its
/// place when the layout is recomputed, and a new panel inherits the
/// side of the ones already present.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    #[default]
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    pub fn is_vertical(self) -> bool {
        matches!(self, Side::Top | Side::Bottom)
    }

    pub fn is_horizontal(self) -> bool {
        !self.is_vertical()
    }

    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Top => "top",
            Side::Bottom => "bottom",
        }
    }
}

impl FromStr for Side {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "left" | "l" | "west" => Ok(Side::Left),
            "right" | "r" | "east" => Ok(Side::Right),
            "top" | "t" | "up" | "north" => Ok(Side::Top),
            "bottom" | "b" | "down" | "south" => Ok(Side::Bottom),
            _ => Err("not a side (expected left, right, top or bottom)"),
        }
    }
}

/// the areas of the various parts of a panel. It's
/// also where a state usually checks how many panels
/// there are, and their respective positions
#[derive(Debug, Clone)]
pub struct Areas {
    /// the whole box of the panel, border included
    pub box_area: Area,
    pub state: Area,
    pub status: Area,
    pub input: Area,
    pub purpose: Option<Area>,
    pub pos_idx: usize, // from left to right (or top to bottom)
    pub nb_pos: usize,  // number of displayed panels
    pub side: Side,
}

const MINIMAL_PANEL_HEIGHT: u16 = 4;
const MINIMAL_PANEL_WIDTH: u16 = 8;
const MINIMAL_SCREEN_WIDTH: u16 = 16;

enum Slot<'a> {
    Panel(usize),
    New(&'a mut Areas),
}

impl Areas {
    /// compute an area for a new panel which will be inserted
    pub fn create(
        present_panels: &mut [Panel],
        layout_instructions: &LayoutInstructions,
        mut insertion_idx: usize,
        screen: Screen,
        with_preview: bool, // slightly larger last panel
    ) -> Self {
        if insertion_idx > present_panels.len() {
            insertion_idx = present_panels.len();
        }
        let side = present_panels
            .first()
            .map(|p| p.areas.side)
            .unwrap_or_default();
        let mut areas = Areas {
            box_area: Area::uninitialized(),
            state: Area::uninitialized(),
            status: Area::uninitialized(),
            input: Area::uninitialized(),
            purpose: None,
            pos_idx: 0,
            nb_pos: 1,
            side,
        };
        let mut slots = Vec::with_capacity(present_panels.len() + 1);
        for i in 0..insertion_idx {
            slots.push(Slot::Panel(i));
        }
        slots.push(Slot::New(&mut areas));
        for i in insertion_idx..present_panels.len() {
            slots.push(Slot::Panel(i));
        }
        Self::compute_areas(
            present_panels,
            layout_instructions,
            &mut slots,
            screen,
            with_preview,
        );
        areas
    }

    pub fn resize_all(
        panels: &mut [Panel],
        layout_instructions: &LayoutInstructions,
        screen: Screen,
        with_preview: bool, // slightly larger last panel
    ) {
        let mut slots = Vec::new();
        for i in 0..panels.len() {
            slots.push(Slot::Panel(i));
        }
        Self::compute_areas(
            panels,
            layout_instructions,
            &mut slots,
            screen,
            with_preview,
        );
    }

    fn compute_areas(
        panels: &mut [Panel],
        layout_instructions: &LayoutInstructions,
        slots: &mut [Slot],
        screen: Screen,
        with_preview: bool, // slightly larger last panel
    ) {
        let screen_height = screen.height.max(MINIMAL_PANEL_HEIGHT);
        let screen_width = screen.width.max(MINIMAL_SCREEN_WIDTH);
        // all panels share the side of the first slot (the side is moved
        // for the whole stack at once)
        let side = match &slots[0] {
            Slot::Panel(idx) => panels[*idx].areas.side,
            Slot::New(areas) => areas.side,
        };
        if side.is_vertical() {
            Self::compute_vertical(panels, slots, screen_width, screen_height, side);
        } else {
            Self::compute_horizontal(
                panels,
                layout_instructions,
                slots,
                screen_width,
                screen_height,
                with_preview,
                side,
            );
        }
    }

    /// columns, from left to right
    #[allow(clippy::too_many_arguments)]
    fn compute_horizontal(
        panels: &mut [Panel],
        layout_instructions: &LayoutInstructions,
        slots: &mut [Slot],
        screen_width: u16,
        screen_height: u16,
        with_preview: bool,
        side: Side,
    ) {
        let n = slots.len() as u16;

        // compute auto/default panel widths
        let mut panel_width = if with_preview {
            3 * screen_width / (3 * n + 1)
        } else {
            screen_width / n
        };
        if panel_width < MINIMAL_PANEL_WIDTH {
            panel_width = panel_width.max(MINIMAL_PANEL_WIDTH);
        }
        let nb_pos = slots.len();
        let mut panel_widths = vec![panel_width; nb_pos];
        panel_widths[nb_pos - 1] =
            screen_width.saturating_sub((nb_pos as u16 - 1) * panel_width).max(1);

        // adjust panel widths with layout instructions
        if nb_pos > 1 {
            for instruction in &layout_instructions.instructions {
                debug!("Applying {:?}", instruction);
                debug!("panel_widths before: {:?}", &panel_widths);
                match *instruction {
                    LayoutInstruction::Clear => {} // not supposed to happen
                    LayoutInstruction::MoveDivider { divider, dx } => {
                        if divider + 1 >= nb_pos {
                            continue;
                        }
                        let (decr, incr, diff) = if dx < 0 {
                            (divider, divider + 1, (-dx) as u16)
                        } else {
                            (divider + 1, divider, dx as u16)
                        };
                        let diff = diff.min(
                            panel_widths[decr].saturating_sub(MINIMAL_PANEL_WIDTH),
                        );
                        panel_widths[decr] -= diff;
                        panel_widths[incr] += diff;
                    }
                    LayoutInstruction::SetPanelWidth { panel, width } => {
                        if panel >= nb_pos {
                            continue;
                        }
                        let width = width.max(MINIMAL_PANEL_WIDTH);
                        if width > panel_widths[panel] {
                            let mut diff = width - panel_widths[panel];
                            // as we try to increase the width of 'panel' we have to decrease the
                            // widths of the other ones
                            while diff > 0 {
                                let mut freed = 0;
                                let step = diff / (nb_pos as u16 - 1);
                                for i in 0..nb_pos {
                                    if i != panel {
                                        let step = step.min(
                                            panel_widths[i].saturating_sub(MINIMAL_PANEL_WIDTH),
                                        );
                                        panel_widths[i] -= step;
                                        freed += step;
                                    }
                                }
                                if freed == 0 {
                                    break;
                                }
                                diff -= freed;
                                panel_widths[panel] += freed;
                            }
                        } else {
                            // we distribute the freed width among other panels
                            let freed = panel_widths[panel] - width;
                            panel_widths[panel] = width;
                            let step = freed / (nb_pos as u16 - 1);
                            for i in 0..nb_pos {
                                if i != panel {
                                    panel_widths[i] += step;
                                }
                            }
                            let rem = freed - (nb_pos as u16 - 1) * step;
                            for i in 0..nb_pos {
                                if i != panel {
                                    panel_widths[i] += rem;
                                    break;
                                }
                            }
                        }
                    }
                }
                debug!("panel_widths after: {:?}", &panel_widths);
            }
        }

        // compute the areas of each slot, and give it to their panels
        let mut x = 0;
        #[allow(clippy::needless_range_loop)]
        for slot_idx in 0..nb_pos {
            let panel_width = panel_widths[slot_idx];
            let areas: &mut Areas = match &mut slots[slot_idx] {
                Slot::Panel(panel_idx) => &mut panels[*panel_idx].areas,
                Slot::New(areas) => areas,
            };
            areas.side = side;
            areas.box_area = Area::new(x, 0, panel_width, screen_height);
            let inner_width = panel_width.saturating_sub(2).max(1);
            // the box holds the tree, then one status line and one input line
            areas.state = Area::new(1 + x, 1, inner_width, screen_height.saturating_sub(4).max(1));
            areas.status = Area::new(
                1 + x,
                screen_height.saturating_sub(3),
                inner_width,
                1,
            );
            areas.input = Area::new(
                1 + x,
                screen_height.saturating_sub(2),
                inner_width,
                1,
            );
            if slot_idx == nb_pos - 1 {
                // the char at the bottom right of the terminal should not be touched
                // (it makes some terminals flicker) so the input area is one char shorter
                areas.input.width = areas.input.width.saturating_sub(1);
            }
            areas.purpose = if slot_idx > 0 {
                // the purpose area is over the panel at left
                let area_width = panel_widths[slot_idx - 1] / 2;
                Some(Area::new(
                    x.saturating_sub(area_width),
                    screen_height.saturating_sub(2),
                    area_width,
                    1,
                ))
            } else {
                None
            };
            areas.pos_idx = slot_idx;
            areas.nb_pos = nb_pos;
            x += panel_width;
        }
    }

    /// rows, from top to bottom (or bottom to top for `Side::Bottom`)
    fn compute_vertical(
        panels: &mut [Panel],
        slots: &mut [Slot],
        screen_width: u16,
        screen_height: u16,
        side: Side,
    ) {
        let nb_pos = slots.len();
        let n = nb_pos as u16;
        let base_height = screen_height / n;
        let mut heights = vec![base_height; nb_pos];
        heights[nb_pos - 1] = screen_height - base_height * (n - 1);
        // visual regions, top to bottom
        let mut regions = Vec::with_capacity(nb_pos);
        let mut y = 0;
        for height in heights {
            regions.push((y, height));
            y += height;
        }
        #[allow(clippy::needless_range_loop)]
        for slot_idx in 0..nb_pos {
            let region_idx = if side == Side::Bottom {
                nb_pos - 1 - slot_idx
            } else {
                slot_idx
            };
            let (y, height) = regions[region_idx];
            let areas: &mut Areas = match &mut slots[slot_idx] {
                Slot::Panel(panel_idx) => &mut panels[*panel_idx].areas,
                Slot::New(areas) => areas,
            };
            areas.side = side;
            areas.box_area = Area::new(0, y, screen_width, height);
            let inner_width = screen_width.saturating_sub(2).max(1);
            areas.state = Area::new(1, y + 1, inner_width, height.saturating_sub(4).max(1));
            areas.status = Area::new(1, y + height.saturating_sub(3), inner_width, 1);
            areas.input = Area::new(1, y + height.saturating_sub(2), inner_width, 1);
            if region_idx == nb_pos - 1 {
                areas.input.width = areas.input.width.saturating_sub(1);
            }
            areas.purpose = if slot_idx > 0 {
                Some(Area::new(0, y.saturating_sub(1), screen_width / 2, 1))
            } else {
                None
            };
            areas.pos_idx = slot_idx;
            areas.nb_pos = nb_pos;
        }
    }

    /// whether a screen position is in this panel (box included)
    pub fn contains(
        &self,
        x: u16,
        y: u16,
    ) -> bool {
        x >= self.box_area.left
            && x < self.box_area.left.saturating_add(self.box_area.width)
            && y >= self.box_area.top
            && y < self.box_area.top.saturating_add(self.box_area.height)
    }

    pub fn is_first(&self) -> bool {
        self.pos_idx == 0
    }
    pub fn is_last(&self) -> bool {
        self.pos_idx + 1 == self.nb_pos
    }
}
