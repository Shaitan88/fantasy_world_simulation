//! Units do not implicitly mix money and population. Ledger associates Money with a currency via account metadata.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Money(u64);
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct People(u64);
macro_rules! checked_units {
    ($t:ident) => {
        impl $t {
            pub const fn new(n: u64) -> Self {
                Self(n)
            }
            pub const fn raw(self) -> u64 {
                self.0
            }
            pub fn checked_add(self, other: Self) -> Option<Self> {
                self.0.checked_add(other.0).map(Self)
            }
            pub fn checked_sub(self, other: Self) -> Option<Self> {
                self.0.checked_sub(other.0).map(Self)
            }
        }
    };
}
checked_units!(Money);
checked_units!(People);
