use crate::config::{
    Action, AllySide, ChoiceSkill, MasterSkill, OrderChange, Skill, SkillChoice, TWO_ALLY_DIALOG,
};
use anyhow::{Result, anyhow, bail, ensure};
use serde::Serialize;
use std::{iter::Peekable, str::CharIndices};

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
    let mut spell_seen = false;
    for (wave, commands) in command.split(",#,").enumerate() {
        let wave = u8::try_from(wave + 1).map_err(|_| error(wave_start, "more than 255 waves"))?;
        let mut turn_start = wave_start;
        for (turn, commands) in commands.split(',').enumerate() {
            turns.push(parse_turn(
                wave,
                turn + 1,
                commands,
                turn_start,
                &mut spell_seen,
            )?);
            turn_start += commands.len() + 1;
        }
        wave_start += commands.len() + ",#,".len();
    }
    Ok(serde_yaml_ng::to_string(&Fragment { turns })?)
}

fn parse_turn(
    wave: u8,
    turn: usize,
    text: &str,
    start: usize,
    spell_seen: &mut bool,
) -> Result<ImportedTurn> {
    let mut input = text.char_indices().peekable();
    let mut actions = Vec::new();
    let mut cards = None;
    let mut nps = Vec::new();
    let mut attack_started = false;
    let mut charge = None;
    while let Some((offset, code)) = input.next() {
        let pos = start + offset;
        ensure!(
            !attack_started || !matches!(code, 'a'..='l' | 't' | 'x' | 'o'),
            error(
                pos,
                "skills, enemy targets and swaps as well as command spells must precede the attack commands"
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
            'a'..='i' => {
                let index = code as u8 - b'a';
                let servant = index / 3 + 1;
                let slot = index % 3 + 1;
                if input.peek().is_some_and(|&(_, code)| code == 'M') {
                    input.next();
                    actions.push(Action::Transform {
                        transform: Skill {
                            servant,
                            slot,
                            target: None,
                        },
                    });
                    continue;
                }
                let grouped = input.peek().is_some_and(|&(_, code)| code == '(');
                let (choices, transform) = if grouped {
                    input.next();
                    read_sequence(&mut input, start, text.len())?
                } else {
                    (
                        read_skill_target(&mut input, start)?.into_iter().collect(),
                        false,
                    )
                };
                match choices.as_slice() {
                    [] if transform => Action::Transform {
                        transform: Skill {
                            servant,
                            slot,
                            target: None,
                        },
                    },
                    [] => Action::Skill {
                        skill: Skill {
                            servant,
                            slot,
                            target: None,
                        },
                    },
                    [ImportedTarget::Slot(target)] if !grouped => Action::Skill {
                        skill: Skill {
                            servant,
                            slot,
                            target: Some(*target),
                        },
                    },
                    _ => {
                        let action = actions.len() + 1;
                        let choices = choices
                            .into_iter()
                            .enumerate()
                            .map(|(step, choice)| {
                                let step = step + 1;
                                let dialog = format!("w{wave}-t{turn}-a{action}-step{step}");
                                match choice {
                                    ImportedTarget::Slot(target) => {
                                        SkillChoice::Target { dialog, target }
                                    }
                                    ImportedTarget::Side(side) => SkillChoice::Side {
                                        dialog: if grouped {
                                            dialog
                                        } else {
                                            TWO_ALLY_DIALOG.into()
                                        },
                                        side,
                                    },
                                    ImportedTarget::Option { option, count } => {
                                        SkillChoice::Option {
                                            dialog,
                                            option,
                                            option_count: Some(count),
                                        }
                                    }
                                }
                            })
                            .collect();
                        Action::SkillChoice {
                            skill_choice: ChoiceSkill {
                                servant,
                                slot,
                                choices,
                                transform,
                            },
                        }
                    }
                }
            }
            'j'..='l' => {
                let (target, choice) = match read_skill_target(&mut input, start)? {
                    Some(ImportedTarget::Slot(slot)) => (Some(slot), None),
                    Some(ImportedTarget::Side(side)) => (
                        None,
                        Some(SkillChoice::Side {
                            dialog: TWO_ALLY_DIALOG.into(),
                            side,
                        }),
                    ),
                    Some(ImportedTarget::Option { option, count }) => (
                        None,
                        Some(SkillChoice::Option {
                            dialog: format!("w{wave}-t{turn}-a{}-step1", actions.len() + 1),
                            option,
                            option_count: Some(count),
                        }),
                    ),
                    None => (None, None),
                };
                Action::MasterSkill {
                    master_skill: MasterSkill {
                        after_actor: None,
                        slot: code as u8 - b'j' + 1,
                        choice,
                        target,
                        order_change: None,
                    },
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
                        after_actor: None,
                        slot: 3,
                        choice: None,
                        target: None,
                        order_change: Some(
                            OrderChange::new(front, sub + 3).map_err(anyhow::Error::msg)?,
                        ),
                    },
                }
            }
            'o' => {
                let slot = read_digit(
                    input.next(),
                    start,
                    text.len(),
                    1..=3,
                    "command spell target",
                )?;
                ensure!(
                    !*spell_seen,
                    error(pos, "only one command spell per quest is supported")
                );
                *spell_seen = true;
                charge = Some((pos, actions.len(), slot));
                Action::CommandSpell {
                    command_spell_np: slot,
                }
            }
            '(' | ')' => bail!(error(pos, "a target sequence must follow a servant skill")),
            '[' | ']' | 'K' | 'U' | '7' | '8' | 'M' => {
                bail!(error(
                    pos,
                    "skill choices and transformations are unsupported here"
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
    if let Some((pos, index, slot)) = charge {
        ensure!(
            matches!(actions.get(index+1),Some(Action::Np{np}) if *np==slot)
                && cards.is_none_or(|(count, _)| count == 0),
            error(
                pos,
                "command spell requires the same slot's NP immediately afterward"
            )
        );
    }
    Ok(ImportedTurn {
        wave,
        actions,
        cards_before_np: cards.map(|(count, _)| count).filter(|&count| count != 0),
    })
}

enum ImportedTarget {
    Slot(u8),
    Side(AllySide),
    Option { option: u8, count: u8 },
}

fn read_sequence(
    input: &mut Peekable<CharIndices<'_>>,
    start: usize,
    end: usize,
) -> Result<(Vec<ImportedTarget>, bool)> {
    let mut transform = false;
    let mut targets = Vec::new();
    loop {
        let Some(&(offset, code)) = input.peek() else {
            bail!(error(start + end, "unclosed skill target sequence"));
        };
        if code == ')' {
            input.next();
            ensure!(
                !targets.is_empty() || transform,
                error(start + offset, "empty skill target sequence")
            );
            return Ok((targets, transform));
        }
        if code == 'M' {
            ensure!(
                !transform,
                error(start + offset, "duplicate transformation marker")
            );
            transform = true;
            input.next();
            continue;
        }
        let step = read_skill_target(input, start)?
            .ok_or_else(|| error(start + offset, "invalid skill target in sequence"))?;
        targets.push(step);
    }
}

fn read_skill_target(
    input: &mut Peekable<CharIndices<'_>>,
    start: usize,
) -> Result<Option<ImportedTarget>> {
    let Some(&(offset, code)) = input.peek() else {
        return Ok(None);
    };
    let (option, count) = match code {
        '1'..='3' => {
            input.next();
            return Ok(Some(ImportedTarget::Slot(code as u8 - b'0')));
        }
        '7' | '8' => {
            input.next();
            return Ok(Some(ImportedTarget::Side(if code == '7' {
                AllySide::Left
            } else {
                AllySide::Right
            })));
        }
        'K' => (1, 2),
        'U' => (2, 2),
        '[' => {
            input.next();
            let mut code = String::new();
            loop {
                match input.next() {
                    Some((_, ']')) => break,
                    Some((_, token @ ('2' | '3' | 'A'..='C' | 'h'))) => code.push(token),
                    Some((at, _)) => bail!(error(start + at, "invalid bracketed skill choice")),
                    None => bail!(error(start + offset, "unclosed bracketed skill choice")),
                }
            }
            let (option, count) = match code.as_str() {
                "Ch2A" => (1, 2),
                "Ch2B" => (2, 2),
                "Ch3A" => (1, 3),
                "Ch3B" => (2, 3),
                "Ch3C" => (3, 3),
                _ => bail!(error(start + offset, "unknown bracketed skill choice")),
            };
            return Ok(Some(ImportedTarget::Option { option, count }));
        }
        'M' => bail!(error(
            start + offset,
            "skill choices and transformations are unsupported here"
        )),
        _ => return Ok(None),
    };
    input.next();
    Ok(Some(ImportedTarget::Option { option, count }))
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
