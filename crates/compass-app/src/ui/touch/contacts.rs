use std::collections::BTreeMap;

const PAN_SLOP: f32 = 8.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct NativeId(pub(super) u32);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Position {
    pub(super) x: f32,
    pub(super) y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Action {
    Touch {
        id: u64,
        phase: Phase,
        position: Position,
    },
    Scroll {
        phase: Phase,
        origin: Position,
        delta: Position,
    },
}

#[derive(Clone, Copy, Debug)]
struct Contact {
    id: u64,
    position: Position,
}

#[derive(Clone, Copy, Debug, Default)]
enum Gesture {
    #[default]
    Idle,
    Single(NativeId),
    Pair {
        origin: Position,
        previous: Position,
        scrolling: bool,
    },
    Draining,
}

#[derive(Debug, Default)]
pub(super) struct Contacts {
    active: BTreeMap<NativeId, Contact>,
    next_id: u64,
    gesture: Gesture,
}

impl Contacts {
    pub(super) fn update(
        &mut self,
        native: NativeId,
        phase: Phase,
        position: Position,
    ) -> Vec<Action> {
        if phase == Phase::Started {
            return self.start(native, position);
        }

        let Some(contact) = self.active.get_mut(&native) else {
            return Vec::new();
        };
        contact.position = position;
        if phase == Phase::Cancelled {
            return self.cancel();
        }

        let action = match self.gesture {
            Gesture::Single(_) => Some(Action::Touch { id: contact.id, phase, position }),
            Gesture::Pair { origin, previous, scrolling } if phase == Phase::Ended => {
                let centre = self.centre();
                scrolling.then_some(Action::Scroll {
                    phase,
                    origin,
                    delta: Position { x: centre.x - previous.x, y: centre.y - previous.y },
                })
            }
            Gesture::Pair { .. } => self.pan(),
            Gesture::Idle | Gesture::Draining => None,
        };

        if phase == Phase::Ended {
            self.active.remove(&native);
            self.gesture = if self.active.is_empty() {
                Gesture::Idle
            } else {
                Gesture::Draining
            };
        }

        action.into_iter().collect()
    }

    pub(super) fn cancel(&mut self) -> Vec<Action> {
        let action = match self.gesture {
            Gesture::Single(native) => self.active.get(&native).map(|contact| Action::Touch {
                id: contact.id,
                phase: Phase::Cancelled,
                position: contact.position,
            }),
            Gesture::Pair { origin, scrolling: true, .. } => Some(Action::Scroll {
                phase: Phase::Cancelled,
                origin,
                delta: Position::default(),
            }),
            _ => None,
        };
        self.active.clear();
        self.gesture = Gesture::Idle;

        action.into_iter().collect()
    }

    fn start(&mut self, native: NativeId, position: Position) -> Vec<Action> {
        let mut actions = if self.active.contains_key(&native) {
            self.cancel()
        } else {
            Vec::new()
        };
        self.next_id = self
            .next_id
            .checked_add(1)
            .expect("touch identifiers cannot exhaust u64");
        self.active
            .insert(native, Contact { id: self.next_id, position });

        match self.gesture {
            Gesture::Idle => {
                self.gesture = Gesture::Single(native);
                actions.push(Action::Touch { id: self.next_id, phase: Phase::Started, position });
            }
            Gesture::Single(first) => {
                let first = self.active[&first];
                actions.push(Action::Touch {
                    id: first.id,
                    phase: Phase::Cancelled,
                    position: first.position,
                });
                let origin = self.centre();
                self.gesture = Gesture::Pair { origin, previous: origin, scrolling: false };
            }
            Gesture::Pair { origin, scrolling, .. } => {
                if scrolling {
                    actions.push(Action::Scroll {
                        phase: Phase::Cancelled,
                        origin,
                        delta: Position::default(),
                    });
                }
                self.gesture = Gesture::Draining;
            }
            Gesture::Draining => {}
        }

        actions
    }

    fn centre(&self) -> Position {
        let mut contacts = self.active.values();
        let first = contacts
            .next()
            .expect("a pair has its first contact")
            .position;
        let second = contacts
            .next()
            .expect("a pair has its second contact")
            .position;

        Position {
            x: first.x.midpoint(second.x),
            y: first.y.midpoint(second.y),
        }
    }

    fn pan(&mut self) -> Option<Action> {
        let Gesture::Pair { origin, previous, scrolling } = self.gesture else {
            return None;
        };
        let centre = self.centre();
        let delta = Position { x: centre.x - previous.x, y: centre.y - previous.y };
        if !scrolling && delta.x.hypot(delta.y) <= PAN_SLOP {
            return None;
        }

        self.gesture = Gesture::Pair { origin, previous: centre, scrolling: true };

        Some(Action::Scroll {
            phase: if scrolling {
                Phase::Moved
            } else {
                Phase::Started
            },
            origin,
            delta,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32) -> Position {
        Position { x, y }
    }

    fn send(contacts: &mut Contacts, id: u32, phase: Phase, x: f32, y: f32) -> Vec<Action> {
        contacts.update(NativeId(id), phase, at(x, y))
    }

    fn pair(contacts: &mut Contacts) {
        send(contacts, 7, Phase::Started, 20., 40.);
        send(contacts, 9, Phase::Started, 60., 40.);
    }

    #[test]
    fn a_reused_native_id_gets_a_fresh_gesture_id() {
        let mut contacts = Contacts::default();
        let first = send(&mut contacts, 7, Phase::Started, 20., 40.);
        send(&mut contacts, 7, Phase::Ended, 20., 40.);
        let second = send(&mut contacts, 7, Phase::Started, 20., 40.);

        assert!(
            matches!(first.as_slice(), [Action::Touch { id: 1, .. }]),
            "the first contact starts gesture 1"
        );
        assert!(
            matches!(second.as_slice(), [Action::Touch { id: 2, .. }]),
            "reusing a native ID starts gesture 2"
        );
    }

    #[test]
    fn an_unrelated_move_or_release_does_not_finish_the_first_touch() {
        let mut contacts = Contacts::default();
        send(&mut contacts, 7, Phase::Started, 20., 40.);

        assert_eq!(send(&mut contacts, 9, Phase::Moved, 90., 90.), Vec::new());
        assert_eq!(send(&mut contacts, 9, Phase::Ended, 90., 90.), Vec::new());
        assert_eq!(
            send(&mut contacts, 7, Phase::Ended, 25., 40.),
            vec![Action::Touch { id: 1, phase: Phase::Ended, position: at(25., 40.) }]
        );
    }

    #[test]
    fn a_second_finger_cancels_the_first_instead_of_clicking_it() {
        let mut contacts = Contacts::default();
        send(&mut contacts, 7, Phase::Started, 20., 40.);
        send(&mut contacts, 7, Phase::Moved, 22., 40.);

        assert_eq!(
            send(&mut contacts, 9, Phase::Started, 60., 40.),
            vec![Action::Touch {
                id: 1,
                phase: Phase::Cancelled,
                position: at(22., 40.)
            }]
        );
        assert_eq!(send(&mut contacts, 7, Phase::Ended, 22., 40.), Vec::new());
        assert_eq!(send(&mut contacts, 9, Phase::Ended, 60., 40.), Vec::new());
    }

    #[test]
    fn two_fingers_scroll_by_their_centre_and_keep_the_original_target() {
        let mut contacts = Contacts::default();
        pair(&mut contacts);

        assert_eq!(send(&mut contacts, 7, Phase::Moved, 20., 44.), Vec::new());
        assert_eq!(
            send(&mut contacts, 9, Phase::Moved, 60., 60.),
            vec![Action::Scroll {
                phase: Phase::Started,
                origin: at(40., 40.),
                delta: at(0., 12.),
            }]
        );
        assert_eq!(
            send(&mut contacts, 7, Phase::Moved, 20., 64.),
            vec![Action::Scroll {
                phase: Phase::Moved,
                origin: at(40., 40.),
                delta: at(0., 10.),
            }]
        );
        assert_eq!(
            send(&mut contacts, 9, Phase::Ended, 60., 60.),
            vec![Action::Scroll {
                phase: Phase::Ended,
                origin: at(40., 40.),
                delta: Position::default(),
            }]
        );
        assert_eq!(send(&mut contacts, 7, Phase::Moved, 20., 100.), Vec::new());
        assert_eq!(send(&mut contacts, 7, Phase::Ended, 20., 100.), Vec::new());
    }

    #[test]
    fn a_third_finger_cancels_scrolling_until_every_finger_is_released() {
        let mut contacts = Contacts::default();
        pair(&mut contacts);
        send(&mut contacts, 7, Phase::Moved, 20., 80.);

        assert!(
            matches!(
                send(&mut contacts, 11, Phase::Started, 100., 40.).as_slice(),
                [Action::Scroll { phase: Phase::Cancelled, .. }]
            ),
            "the third finger cancels scrolling"
        );
        assert_eq!(send(&mut contacts, 11, Phase::Ended, 100., 40.), Vec::new());
        assert_eq!(send(&mut contacts, 7, Phase::Moved, 20., 100.), Vec::new());
        assert_eq!(send(&mut contacts, 7, Phase::Ended, 20., 100.), Vec::new());
        assert_eq!(send(&mut contacts, 9, Phase::Ended, 60., 40.), Vec::new());
        assert!(
            matches!(
                send(&mut contacts, 9, Phase::Started, 60., 40.).as_slice(),
                [Action::Touch { phase: Phase::Started, .. }]
            ),
            "a new contact works once all three fingers are released"
        );
    }

    #[test]
    fn releasing_a_finger_keeps_its_final_scroll_displacement() {
        let mut contacts = Contacts::default();
        pair(&mut contacts);
        send(&mut contacts, 7, Phase::Moved, 20., 60.);

        assert_eq!(
            send(&mut contacts, 7, Phase::Ended, 20., 80.),
            vec![Action::Scroll {
                phase: Phase::Ended,
                origin: at(40., 40.),
                delta: at(0., 10.),
            }]
        );
    }

    #[test]
    fn cancellation_unwinds_a_single_touch_and_allows_a_new_one() {
        let mut contacts = Contacts::default();
        send(&mut contacts, 7, Phase::Started, 20., 40.);

        assert_eq!(
            contacts.cancel(),
            vec![Action::Touch {
                id: 1,
                phase: Phase::Cancelled,
                position: at(20., 40.)
            }]
        );
        assert_eq!(contacts.cancel(), Vec::new());
        assert_eq!(send(&mut contacts, 7, Phase::Ended, 20., 40.), Vec::new());
        assert!(
            matches!(
                send(&mut contacts, 7, Phase::Started, 20., 40.).as_slice(),
                [Action::Touch { id: 2, phase: Phase::Started, .. }]
            ),
            "a new contact starts after cancellation"
        );
    }

    #[test]
    fn capture_loss_cancels_the_pair_and_discards_its_remaining_updates() {
        let mut contacts = Contacts::default();
        pair(&mut contacts);
        send(&mut contacts, 7, Phase::Moved, 20., 80.);

        assert!(
            matches!(
                send(&mut contacts, 7, Phase::Cancelled, 20., 80.).as_slice(),
                [Action::Scroll { phase: Phase::Cancelled, .. }]
            ),
            "capture loss cancels the pair"
        );
        assert_eq!(send(&mut contacts, 9, Phase::Moved, 60., 80.), Vec::new());
        assert_eq!(send(&mut contacts, 9, Phase::Ended, 60., 80.), Vec::new());
    }
}
