use crate::config::{Action, MasterSkill, OrderChange, Skill};
use anyhow::{Result, anyhow, bail, ensure};
use serde::Serialize;

#[derive(Serialize)]
struct Fragment {
    turns: Vec<ImportedTurn>,
}

#[derive(Serialize)]
struct ImportedTurn {
    wave: u8,
    actions: Vec<Action>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cards_before_np: Option<u8>,
}

pub(super) fn yaml(command: &str) -> Result<String> {
    let mut turns = Vec::new();
    let mut wave_start = 1;
    for (wave, commands) in command.split(",#,").enumerate() {
        let wave = u8::try_from(wave + 1).map_err(|_| error(wave_start, "more than 255 waves"))?;
        let mut turn_start = wave_start;
        for turn in commands.split(',') {
            turns.push(parse_turn(wave, turn, turn_start)?);
            turn_start += turn.len() + 1;
        }
        wave_start += commands.len() + ",#,".len();
    }
    Ok(serde_yaml_ng::to_string(&Fragment { turns })?)
}

fn parse_turn(wave: u8, text: &str, start: usize) -> Result<ImportedTurn> {
    let mut input = text.char_indices().peekable();
    let mut actions = Vec::new();
    let mut cards = None;
    let mut nps = Vec::new();
    let mut attack_started = false;
    while let Some((offset, code)) = input.next() {
        let pos = start + offset;
        ensure!(
            !attack_started || !matches!(code, 'a'..='l' | 't' | 'x'),
            error(
                pos,
                "skills, enemy targets and swaps must precede the attack commands"
            )
        );
        let action = match code {
            '0' => {
                attack_started = true;
                continue;
            }
            'n' => {
                attack_started = true;
                ensure!(
                    cards.is_none(),
                    error(pos, "repeated cards-before-NP command")
                );
                let digit = read_digit(input.next(), start, text.len(), 0..=2, "cards before NP")?;
                cards = Some((digit, pos));
                continue;
            }
            '4'..='6' => {
                attack_started = true;
                let np = code as u8 - b'4' + 1;
                ensure!(!nps.contains(&np), error(pos, "repeated NP slot"));
                nps.push(np);
                Action::Np { np }
            }
            'a'..='l' => {
                let index = code as u8 - b'a';
                let target = match input.peek() {
                    Some(&(_, digit @ '1'..='3')) => {
                        input.next();
                        Some(digit as u8 - b'0')
                    }
                    _ => None,
                };
                if index < 9 {
                    Action::Skill {
                        skill: Skill {
                            servant: index / 3 + 1,
                            slot: index % 3 + 1,
                            target,
                        },
                    }
                } else {
                    Action::MasterSkill {
                        master_skill: MasterSkill {
                            slot: index - 8,
                            target,
                            order_change: None,
                        },
                    }
                }
            }
            't' => Action::EnemyTarget {
                enemy_target: read_digit(input.next(), start, text.len(), 1..=3, "enemy slot")?,
            },
            'x' => {
                let front = read_digit(input.next(), start, text.len(), 1..=3, "front slot")?;
                let sub = read_digit(input.next(), start, text.len(), 1..=3, "reserve slot")?;
                Action::MasterSkill {
                    master_skill: MasterSkill {
                        slot: 3,
                        target: None,
                        order_change: Some(
                            OrderChange::new(front, sub + 3).map_err(anyhow::Error::msg)?,
                        ),
                    },
                }
            }
            'o' => bail!(error(pos, "command spells are unsupported")),
            '(' | ')' => bail!(error(pos, "multiple skill targets are unsupported")),
            '[' | ']' | 'K' | 'U' | '7' | '8' | 'M' => {
                bail!(error(
                    pos,
                    "skill choices and transformations are unsupported"
                ));
            }
            _ => bail!(error(pos, format_args!("unknown code {code:?}"))),
        };
        actions.push(action);
    }
    if let Some((count, pos)) = cards {
        ensure!(
            count == 0 || (!nps.is_empty() && usize::from(count) + nps.len() <= 3),
            error(
                pos,
                "cards before NP require an NP and a total of at most three cards"
            )
        );
    }
    Ok(ImportedTurn {
        wave,
        actions,
        cards_before_np: cards.map(|(count, _)| count).filter(|&count| count != 0),
    })
}

fn read_digit(
    token: Option<(usize, char)>,
    start: usize,
    end: usize,
    range: std::ops::RangeInclusive<u8>,
    field: &str,
) -> Result<u8> {
    if let Some((_, code @ '0'..='9')) = token {
        let digit = code as u8 - b'0';
        if range.contains(&digit) {
            return Ok(digit);
        }
    }
    let offset = token.map_or(end, |(offset, _)| offset);
    bail!(error(
        start + offset,
        format_args!("{field} must be {} to {}", range.start(), range.end())
    ))
}

fn error(pos: usize, message: impl std::fmt::Display) -> anyhow::Error {
    anyhow!("skillCommand byte {pos}: {message}")
}
