use std::ops::{BitAnd, BitOr, Not};

use crate::{Filter, IntoFilter};

/// A reusable filter expression, combined with `&`, `|`, and `!`.
/// Construct with `Q(("score__gte", 10))` or `Q([lookup(...), lookup(...)])`.
#[derive(Clone, Debug)]
pub struct QueryCondition {
    filter: Filter,
}

/// Wrap any supported filter in a composable condition.
/// Lookups in one Q() are ANDed; `&`, `|`, and `!` preserve explicit grouping.
/// Use `Q(())` for an empty condition when assembling a filter at runtime.
#[allow(non_snake_case)]
pub fn Q(filter: impl IntoFilter) -> QueryCondition {
    QueryCondition {
        filter: filter.into_filter(),
    }
}

impl Default for QueryCondition {
    fn default() -> Self {
        Q(())
    }
}

impl From<&QueryCondition> for QueryCondition {
    fn from(condition: &QueryCondition) -> Self {
        condition.clone()
    }
}

impl IntoFilter for QueryCondition {
    fn into_filter(self) -> Filter {
        self.filter
    }
}

impl IntoFilter for &QueryCondition {
    fn into_filter(self) -> Filter {
        self.clone().into_filter()
    }
}

macro_rules! logical_operators {
    ($($trait:ident, $method:ident, $variant:ident);* $(;)?) => {$(
        impl<R: Into<QueryCondition>> $trait<R> for QueryCondition {
            type Output = QueryCondition;

            fn $method(self, right: R) -> Self::Output {
                Self {
                    filter: Filter::$variant(vec![self.filter, right.into().filter]),
                }
            }
        }

        impl<R: Into<QueryCondition>> $trait<R> for &QueryCondition {
            type Output = QueryCondition;

            fn $method(self, right: R) -> Self::Output {
                self.clone().$method(right)
            }
        }
    )*};
}

logical_operators! {
    BitAnd, bitand, All;
    BitOr, bitor, Any;
}

impl Not for QueryCondition {
    type Output = Self;

    fn not(self) -> Self {
        Self {
            filter: match self.filter {
                Filter::Not(inner) => *inner,
                filter => Filter::Not(Box::new(filter)),
            },
        }
    }
}

impl Not for &QueryCondition {
    type Output = QueryCondition;

    fn not(self) -> Self::Output {
        !self.clone()
    }
}
