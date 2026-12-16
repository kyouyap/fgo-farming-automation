use super::{Screen, Target, Usage};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Success {
    Normal,
    Great,
    Super,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Refund {
    shown: bool,
    qp: u32,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub(crate) enum EnhancementResult {
    Spend(SpendResult),
    SelectEmbers(super::embers::ResultProof),
}

impl EnhancementResult {
    pub(crate) fn apply(&self, before: &Screen, usage: &mut Usage) -> Result<()> {
        match self {
            Self::Spend(result) => result.apply(before, usage),
            Self::SelectEmbers(result) => result.apply(before, usage),
        }
    }
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpendResult {
    target: Target,
    level: u32,
    qp: u32,
    remaining_exp: Option<u32>,
    success: Option<Success>,
    refund: Option<Refund>,
    base_slot: Option<String>,
    base_rarity: Option<u8>,
}

impl SpendResult {
    pub(crate) fn verify(&self, before: &Screen) -> Result<()> {
        let Screen::Enhance {
            target,
            current,
            after,
            level_cap,
            qp,
            cost,
            ce_bomb,
            exp,
            ..
        } = before
        else {
            anyhow::bail!("強化結果に対応する予約がありません");
        };
        ensure!(
            !matches!(target, Target::Skill { .. })
                && self.target == *target
                && self.base_slot.as_ref()
                    == ce_bomb.as_ref().and_then(|proof| proof.base_slot.as_ref())
                && self.base_rarity == ce_bomb.as_ref().map(|proof| proof.base_rarity)
                && (self.success.is_some() || self.refund.is_some()),
            "強化結果と予約の対象が不一致です"
        );
        let refund = if let Some(refund) = &self.refund {
            ensure!(
                refund.shown && refund.qp <= *cost,
                "返還されたQPが不明または範囲外です"
            );
            refund.qp
        } else {
            0
        };
        ensure!(
            qp.checked_sub(*cost)
                .and_then(|balance| balance.checked_add(refund))
                == Some(self.qp),
            "強化後のQP残高が不一致です"
        );

        let bonus = matches!(self.success, Some(Success::Great | Success::Super));
        ensure!(
            (*after..=*level_cap).contains(&self.level) && (self.level == *after || bonus),
            "強化後のレベルが不一致です"
        );
        if self.level == *level_cap {
            ensure!(
                self.remaining_exp.is_none_or(|exp| exp == 0),
                "上限到達後の残り経験値が不一致です"
            );
        } else {
            let remaining = self
                .remaining_exp
                .filter(|&exp| exp > 0)
                .ok_or_else(|| anyhow::anyhow!("強化後の残り経験値が不明です"))?;
            if self.level == *current {
                let expected = exp
                    .as_ref()
                    .and_then(|before| before.remaining.checked_sub(before.gain))
                    .ok_or_else(|| anyhow::anyhow!("強化前の経験値が不明です"))?;
                ensure!(
                    if bonus {
                        remaining < expected
                    } else {
                        remaining == expected
                    },
                    "強化後の残り経験値が不一致です"
                );
            }
        }
        Ok(())
    }

    pub(crate) fn apply(&self, before: &Screen, usage: &mut Usage) -> Result<()> {
        self.verify(before)?;
        usage.level = Some(self.level);
        usage.remaining_exp = if matches!(
            before,
            Screen::Enhance {
                ce_bomb: Some(_),
                ..
            }
        ) {
            None
        } else {
            self.remaining_exp.filter(|&exp| exp > 0)
        };
        Ok(())
    }
}
