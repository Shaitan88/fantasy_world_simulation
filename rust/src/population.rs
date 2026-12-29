//! Settlement cohorts. Named members are counted instead of one anonymous person.
use crate::entity::EntityId;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct CohortKey {
    pub place: EntityId,
    /// Domain-defined group. Migration preserves the group.
    pub group: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cause {
    Household,
    FoodShortage,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    Birth {
        cohort: CohortKey,
        count: u64,
    },
    Death {
        cohort: CohortKey,
        count: u64,
    },
    Migrate {
        from: CohortKey,
        to: CohortKey,
        count: u64,
        cause: Cause,
    },
    Name {
        person: EntityId,
        cohort: CohortKey,
    },
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Cohort {
    pub opening: u64,
    pub anonymous: u64,
    pub named: u64,
    pub born: u64,
    pub died: u64,
    pub arrived: u64,
    pub left: u64,
}

impl Cohort {
    pub fn count(self) -> u128 {
        u128::from(self.anonymous) + u128::from(self.named)
    }

    fn check(self) -> bool {
        u128::from(self.opening) + u128::from(self.born) + u128::from(self.arrived)
            == self.count() + u128::from(self.died) + u128::from(self.left)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Invalid,
    Duplicate,
    Insufficient,
    Overflow,
    Invariant,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Population {
    pub(crate) cohorts: BTreeMap<CohortKey, Cohort>,
    pub(crate) named: BTreeMap<EntityId, CohortKey>,
}

fn add(value: &mut u64, count: u64) -> Result<(), Error> {
    *value = value.checked_add(count).ok_or(Error::Overflow)?;
    Ok(())
}

fn sub(value: &mut u64, count: u64) -> Result<(), Error> {
    *value = value.checked_sub(count).ok_or(Error::Insufficient)?;
    Ok(())
}

impl Population {
    pub fn cohort(&self, key: CohortKey) -> Cohort {
        self.cohorts.get(&key).copied().unwrap_or_default()
    }

    pub fn cohorts(&self) -> impl Iterator<Item = (CohortKey, Cohort)> + '_ {
        self.cohorts.iter().map(|(&key, &row)| (key, row))
    }

    pub fn named(&self) -> impl Iterator<Item = (EntityId, CohortKey)> + '_ {
        self.named.iter().map(|(&id, &key)| (id, key))
    }

    pub fn member(&self, id: EntityId) -> Option<CohortKey> {
        self.named.get(&id).copied()
    }

    pub fn count_at(&self, place: EntityId) -> u128 {
        self.cohorts
            .range(
                CohortKey { place, group: 0 }..=CohortKey {
                    place,
                    group: u16::MAX,
                },
            )
            .map(|(_, row)| row.count())
            .sum()
    }

    pub fn total(&self) -> u128 {
        self.cohorts.values().map(|row| row.count()).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.cohorts.is_empty()
    }

    pub(crate) fn seed(rows: &[(CohortKey, u64)]) -> Result<Self, Error> {
        let mut result = Self::default();
        for &(key, count) in rows {
            if count == 0 || key.group == 0 {
                return Err(Error::Invalid);
            }
            let row = Cohort {
                opening: count,
                anonymous: count,
                ..Cohort::default()
            };
            if result.cohorts.insert(key, row).is_some() {
                return Err(Error::Duplicate);
            }
        }
        Ok(result)
    }

    pub(crate) fn apply(&mut self, change: Change) -> Result<(), Error> {
        match change {
            Change::Birth { cohort, count } => {
                if count == 0 || cohort.group == 0 {
                    return Err(Error::Invalid);
                }
                let row = self.cohorts.entry(cohort).or_default();
                add(&mut row.anonymous, count)?;
                add(&mut row.born, count)?;
            }
            Change::Death { cohort, count } => {
                if count == 0 {
                    return Err(Error::Invalid);
                }
                let row = self.cohorts.get_mut(&cohort).ok_or(Error::Insufficient)?;
                sub(&mut row.anonymous, count)?;
                add(&mut row.died, count)?;
            }
            Change::Migrate {
                from, to, count, ..
            } => {
                if count == 0 || from == to || from.group != to.group {
                    return Err(Error::Invalid);
                }
                let origin = self.cohorts.get_mut(&from).ok_or(Error::Insufficient)?;
                sub(&mut origin.anonymous, count)?;
                add(&mut origin.left, count)?;
                let dest = self.cohorts.entry(to).or_default();
                add(&mut dest.anonymous, count)?;
                add(&mut dest.arrived, count)?;
            }
            Change::Name { person, cohort } => {
                if self.named.contains_key(&person) {
                    return Err(Error::Duplicate);
                }
                let row = self.cohorts.get_mut(&cohort).ok_or(Error::Insufficient)?;
                sub(&mut row.anonymous, 1)?;
                add(&mut row.named, 1)?;
                self.named.insert(person, cohort);
            }
        }
        Ok(())
    }

    pub(crate) fn move_named(&mut self, person: EntityId, place: EntityId) -> Result<(), Error> {
        let from = self.member(person).ok_or(Error::Invariant)?;
        if from.place == place {
            return Ok(());
        }
        let to = CohortKey {
            place,
            group: from.group,
        };
        let row = self.cohorts.get_mut(&from).ok_or(Error::Invariant)?;
        sub(&mut row.named, 1)?;
        add(&mut row.left, 1)?;
        let dest = self.cohorts.entry(to).or_default();
        add(&mut dest.named, 1)?;
        add(&mut dest.arrived, 1)?;
        self.named.insert(person, to);
        Ok(())
    }

    pub(crate) fn retire_named(&mut self, person: EntityId) -> Result<(), Error> {
        let key = self.named.remove(&person).ok_or(Error::Invariant)?;
        let row = self.cohorts.get_mut(&key).ok_or(Error::Invariant)?;
        sub(&mut row.named, 1)?;
        add(&mut row.died, 1)
    }

    pub(crate) fn audit(&self) -> Result<(), Error> {
        let mut memberships = BTreeMap::<_, u64>::new();
        for &key in self.named.values() {
            if !self.cohorts.contains_key(&key) {
                return Err(Error::Invariant);
            }
            add(memberships.entry(key).or_default(), 1)?;
        }
        let mut migration = (0u128, 0u128);
        for (&key, &row) in &self.cohorts {
            if key.group == 0
                || !row.check()
                || row.named != memberships.get(&key).copied().unwrap_or(0)
            {
                return Err(Error::Invariant);
            }
            migration.0 += u128::from(row.arrived);
            migration.1 += u128::from(row.left);
        }
        if migration.0 != migration.1 {
            return Err(Error::Invariant);
        }
        Ok(())
    }
}
