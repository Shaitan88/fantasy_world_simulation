use super::*;

pub(super) type EnforcementKey = (EntityId, l::CurrencyId, u16, Instant, ObligationId);

impl Obligation {
    fn parties(&self, side: Party) -> (EntityId, EntityId) {
        let p = self.promise;
        match side {
            Party::Debtor => (p.debtor, p.creditor),
            Party::Creditor => (p.creditor, p.debtor),
        }
    }

    fn set_party(&mut self, side: Party, next: EntityId) {
        self.original_parties
            .get_or_insert((self.promise.debtor, self.promise.creditor));
        match side {
            Party::Debtor => self.promise.debtor = next,
            Party::Creditor => self.promise.creditor = next,
        }
        self.debtor_heir = None;
        self.creditor_heir = None;
    }

    fn heir(&mut self, side: Party) -> &mut Option<EntityId> {
        match side {
            Party::Debtor => &mut self.debtor_heir,
            Party::Creditor => &mut self.creditor_heir,
        }
    }

    fn check_replacement(
        &self,
        side: Party,
        former: EntityId,
        next: EntityId,
    ) -> Result<(), Error> {
        let (current, other) = self.parties(side);
        if former != current || next == current || next == other {
            return Err(Error::PartyMismatch);
        }
        let bound_security = self
            .security
            .is_some_and(|s| side == Party::Debtor || matches!(s.key, Security::Lien(_)));
        if bound_security || self.guarantee.is_some() || self.mandate.is_some() {
            return Err(Error::EncumberedParty);
        }
        Ok(())
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(super) fn valid_rights(&self) -> bool {
        let p = self.promise;
        let third_party = |id| id != p.debtor && id != p.creditor;
        p.debtor != p.creditor
            && self.debtor_heir.map_or(true, third_party)
            && self.creditor_heir.map_or(true, third_party)
            && self.guarantee.map_or(true, |g| {
                matches!(p.terms, Terms::Money(_))
                    && third_party(g.guarantor)
                    && g.limit != 0
                    && g.limit <= p.amount
                    && g.paid <= g.limit
                    && g.paid <= self.paid
            })
            && self.mandate.map_or(true, |m| {
                matches!(p.terms, Terms::Money(_))
                    && third_party(m.officer)
                    && m.limit != 0
                    && m.limit <= p.amount
                    && m.collected <= m.limit
                    && m.collected <= self.paid
            })
    }

    pub(super) fn enforcement_key(&self) -> Option<EnforcementKey> {
        let Terms::Money(currency) = self.promise.terms else {
            return None;
        };
        let m = self.mandate?;
        (self.remaining() != 0 && !self.uncollectible && m.collected < m.limit).then_some((
            self.promise.debtor,
            currency,
            m.rank,
            self.due,
            self.promise.id,
        ))
    }
}

impl Book {
    pub fn first_enforceable(
        &self,
        debtor: EntityId,
        currency: l::CurrencyId,
        at: Instant,
    ) -> Option<ObligationId> {
        let low = (debtor, currency, 0, Instant::new(0), ObligationId(0));
        let high = (
            debtor,
            currency,
            u16::MAX,
            Instant::new(u64::MAX),
            ObligationId(u64::MAX),
        );
        self.enforcement
            .range(low..=high)
            .find_map(|&(_, _, _, due, id)| (due < at).then_some(id))
    }

    pub fn obligations(&self) -> impl Iterator<Item = &Obligation> {
        self.obligations.values()
    }

    pub(super) fn stage_rights(&self, row: &mut Obligation, e: &Entry) -> Result<(), Error> {
        let c = &e.command;
        let p = row.promise;
        match c.action {
            Action::NominateHeir { side, heir, .. } => {
                if heir == Some(p.debtor) || heir == Some(p.creditor) {
                    return Err(Error::PartyMismatch);
                }
                approve(c, p.debtor)?;
                approve(c, p.creditor)?;
                if let Some(next) = heir {
                    approve(c, next)?;
                }
                let slot = row.heir(side);
                if *slot == heir {
                    return Err(Error::NoChange);
                }
                *slot = heir;
            }
            Action::ReplaceParty {
                side, former, next, ..
            } => {
                row.check_replacement(side, former, next)?;
                approve(c, p.debtor)?;
                approve(c, p.creditor)?;
                approve(c, next)?;
                row.set_party(side, next);
            }
            Action::InheritParty {
                side, former, heir, ..
            } => {
                row.check_replacement(side, former, heir)?;
                if *row.heir(side) != Some(heir) {
                    return Err(Error::Unauthorized);
                }
                approve(c, heir)?;
                row.set_party(side, heir);
            }
            Action::Guarantee {
                guarantor, limit, ..
            } => {
                if !matches!(p.terms, Terms::Money(_)) {
                    return Err(Error::WrongTerms);
                }
                take(row, limit)?;
                if row.guarantee.is_some() {
                    return Err(Error::Duplicate);
                }
                if guarantor == p.debtor || guarantor == p.creditor {
                    return Err(Error::PartyMismatch);
                }
                approve(c, p.debtor)?;
                approve(c, p.creditor)?;
                approve(c, guarantor)?;
                row.guarantee = Some(Guarantee {
                    guarantor,
                    limit,
                    paid: 0,
                });
            }
            Action::ReleaseGuarantee { .. } => {
                approve(c, p.creditor)?;
                if row.guarantee.take().is_none() {
                    return Err(Error::NoChange);
                }
            }
            Action::PayGuarantee { amount, .. } => {
                if e.at <= row.due {
                    return Err(Error::NotDue);
                }
                take(row, amount)?;
                let mut g = row.guarantee.ok_or(Error::Unauthorized)?;
                approve(c, g.guarantor)?;
                if amount > g.limit - g.paid {
                    return Err(Error::Limit);
                }
                if let Some(n) = e.observed {
                    observe(row, n, 0)?;
                }
                g.paid += amount;
                row.guarantee = Some(g);
                row.paid += amount;
            }
            Action::AuthorizeEnforcement {
                officer,
                rank,
                limit,
                ..
            } => {
                if !matches!(p.terms, Terms::Money(_)) {
                    return Err(Error::WrongTerms);
                }
                take(row, limit)?;
                if row.mandate.is_some() {
                    return Err(Error::Duplicate);
                }
                if officer == p.debtor || officer == p.creditor {
                    return Err(Error::PartyMismatch);
                }
                approve(c, p.debtor)?;
                approve(c, p.creditor)?;
                approve(c, officer)?;
                row.mandate = Some(Mandate {
                    officer,
                    rank,
                    limit,
                    collected: 0,
                });
            }
            Action::RevokeEnforcement { .. } => {
                approve(c, p.creditor)?;
                if row.mandate.take().is_none() {
                    return Err(Error::NoChange);
                }
            }
            Action::Enforce { amount, hold, .. } => {
                let Terms::Money(currency) = p.terms else {
                    return Err(Error::WrongTerms);
                };
                if e.at <= row.due {
                    return Err(Error::NotDue);
                }
                let mut m = row.mandate.ok_or(Error::Unauthorized)?;
                if c.actor != m.officer || row.uncollectible {
                    return Err(Error::Unauthorized);
                }
                approve(c, m.officer)?;
                take(row, amount)?;
                if amount > m.limit - m.collected {
                    return Err(Error::Limit);
                }
                if self.first_enforceable(p.debtor, currency, e.at) != Some(p.id) {
                    return Err(Error::Priority);
                }
                if let Some(id) = hold {
                    if row.security.map(|s| s.key) != Some(Security::MoneyHold(id)) {
                        return Err(Error::SecurityMismatch);
                    }
                }
                if let Some(n) = e.observed {
                    observe(row, n, if hold.is_some() { amount } else { 0 })?;
                }
                m.collected += amount;
                row.mandate = Some(m);
                row.paid += amount;
            }
            _ => return Err(Error::Invariant),
        }
        Ok(())
    }
}

impl Action {
    pub(crate) fn rights_v8(&self) -> bool {
        matches!(
            self,
            Self::NominateHeir { .. }
                | Self::ReplaceParty { .. }
                | Self::InheritParty { .. }
                | Self::Guarantee { .. }
                | Self::ReleaseGuarantee { .. }
                | Self::PayGuarantee { .. }
                | Self::AuthorizeEnforcement { .. }
                | Self::RevokeEnforcement { .. }
                | Self::Enforce { .. }
        )
    }
}
