//! Dynamic pool discovery and Token Safety Filter (honeypot / fee-on-transfer rejection).

use alloy_primitives::Address;
use dashmap::DashSet;

/// Verdict returned by the Token Safety Filter prior to admitting a pool into the Hot Path graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenSafetyVerdict {
    Safe,
    Rejected(&'static str),
}

/// Simulated transfer probe output used to detect fee-on-transfer or honeypot ERC20 tokens.
#[derive(Debug, Clone, Copy)]
pub struct TokenProbeResult {
    pub transfer_succeeded: bool,
    pub amount_sent: u128,
    pub amount_received: u128,
    pub sell_back_succeeded: bool,
}

/// Lock-free token allowlist/denylist and automated safety filter.
pub struct TokenSafetyFilter {
    allowlist: DashSet<Address>,
    denylist: DashSet<Address>,
    max_transfer_tax_bps: u32,
}

impl TokenSafetyFilter {
    pub fn new(max_transfer_tax_bps: u32) -> Self {
        let filter = Self {
            allowlist: DashSet::new(),
            denylist: DashSet::new(),
            max_transfer_tax_bps,
        };
        // Pre-seed canonical Base blue-chip tokens
        filter.allowlist.insert(vektor_common::base::WETH);
        filter.allowlist.insert(vektor_common::base::USDC);
        filter
    }

    pub fn allow(&self, token: Address) {
        self.denylist.remove(&token);
        self.allowlist.insert(token);
    }

    pub fn deny(&self, token: Address) {
        self.allowlist.remove(&token);
        self.denylist.insert(token);
    }

    pub fn evaluate(&self, token: Address, probe: Option<TokenProbeResult>) -> TokenSafetyVerdict {
        if self.denylist.contains(&token) {
            return TokenSafetyVerdict::Rejected("token_denylisted");
        }
        if self.allowlist.contains(&token) {
            return TokenSafetyVerdict::Safe;
        }
        let Some(p) = probe else {
            return TokenSafetyVerdict::Rejected("unverified_token_missing_probe");
        };
        if !p.transfer_succeeded || !p.sell_back_succeeded || p.amount_sent == 0 {
            self.deny(token);
            return TokenSafetyVerdict::Rejected("honeypot_or_sell_revert");
        }
        if p.amount_received < p.amount_sent {
            let tax_bps = ((p.amount_sent - p.amount_received) * 10_000) / p.amount_sent;
            if tax_bps > self.max_transfer_tax_bps as u128 {
                self.deny(token);
                return TokenSafetyVerdict::Rejected("fee_on_transfer_exceeds_limit");
            }
        }
        self.allow(token);
        TokenSafetyVerdict::Safe
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::address;

    #[test]
    fn rejects_fee_on_transfer_and_honeypot_tokens() {
        let filter = TokenSafetyFilter::new(0);
        assert_eq!(
            filter.evaluate(vektor_common::base::WETH, None),
            TokenSafetyVerdict::Safe
        );

        let fot_token = address!("1111111111111111111111111111111111111111");
        let fot_verdict = filter.evaluate(
            fot_token,
            Some(TokenProbeResult {
                transfer_succeeded: true,
                amount_sent: 10_000,
                amount_received: 9_500, // 5% tax
                sell_back_succeeded: true,
            }),
        );
        assert_eq!(
            fot_verdict,
            TokenSafetyVerdict::Rejected("fee_on_transfer_exceeds_limit")
        );

        // Subsequent checks hit denylist immediately
        assert_eq!(
            filter.evaluate(fot_token, None),
            TokenSafetyVerdict::Rejected("token_denylisted")
        );
    }
}
