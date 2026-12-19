use super::{Mode, Motion, Operator};

pub(super) enum Command {
    Put { after: bool, count: usize },
    Insert(char),
    Visual,
    Selection(Operator),
    Move(Motion, Option<usize>),
    Operate(Operator, Motion, Option<usize>),
}

#[derive(Default)]
pub(super) struct Pending {
    count: Option<usize>,
    operator: Option<(Operator, Option<usize>)>,
    g: bool,
}

impl Pending {
    pub(super) fn idle(&self) -> bool {
        self.count.is_none() && self.operator.is_none() && !self.g
    }

    /// History commands accept a count, never an operator or a pending g.
    pub(super) fn history_count(&mut self) -> Option<usize> {
        let prefix = std::mem::take(self);
        (!prefix.g && prefix.operator.is_none()).then_some(prefix.count.unwrap_or(1))
    }

    fn repetitions(&self) -> Option<usize> {
        match (self.operator.and_then(|(_, count)| count), self.count) {
            (Some(a), Some(b)) => Some(a.saturating_mul(b)),
            (a, b) => a.or(b),
        }
    }

    /// Consume every prefix on completion or invalid input. Only incomplete
    /// commands retain state between calls.
    pub(super) fn feed(&mut self, mode: Mode, key: char) -> Option<Command> {
        if !self.g && key.is_ascii_digit() && (key != '0' || self.count.is_some()) {
            let digit = key as usize - '0' as usize;
            let value = self.count.unwrap_or(0);
            self.count = Some(value.saturating_mul(10).saturating_add(digit));
            return None;
        }
        if !self.g && key == 'g' {
            self.g = true;
            return None;
        }
        let prefix = std::mem::take(self);
        let count = prefix.repetitions();
        let operator = prefix.operator.map(|(op, _)| op);
        let motion = match key {
            'g' if prefix.g => Motion::First,
            _ if prefix.g => return None,
            'p' | 'P' if operator.is_none() => {
                return Some(Command::Put {
                    after: key == 'p',
                    count: count.unwrap_or(1),
                });
            }
            'v' if operator.is_none() => return Some(Command::Visual),
            'i' | 'a' | 'I' | 'A' | 'o' | 'O' if operator.is_none() && mode == Mode::Normal => {
                return Some(Command::Insert(key));
            }
            'd' | 'c' | 'y' | 'x' => {
                let op = match key {
                    'd' | 'x' => Operator::Delete,
                    'c' => Operator::Change,
                    _ => Operator::Yank,
                };
                if matches!(mode, Mode::Visual { .. }) {
                    return Some(Command::Selection(op));
                }
                if key == 'x' {
                    return operator.is_none().then_some(Command::Operate(
                        op,
                        Motion::Right,
                        count,
                    ));
                }
                if let Some(first) = operator {
                    return (first == op).then_some(Command::Operate(op, Motion::Lines, count));
                }
                self.operator = Some((op, count));
                return None;
            }
            _ => Motion::from_key(key)?,
        };
        Some(match operator {
            Some(op) => Command::Operate(op, motion, count),
            None => Command::Move(motion, count),
        })
    }
}
