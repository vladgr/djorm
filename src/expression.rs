use std::ops::{Add, BitAnd, BitOr, BitXor, Div, Mul, Neg, Not, Rem, Shl, Shr, Sub};

use sea_orm::sea_query::BinOper;

use crate::{BigDecimal, Decimal, LookupValue};

/// A database field reference or a computation involving field values.
/// Construct with `F("field")`, then use as a lookup value in `filter` or `lookup`.
#[derive(Clone, Debug)]
pub struct FieldExpression {
    pub(crate) node: ExpressionNode,
}

#[derive(Clone, Debug)]
pub(crate) enum ExpressionNode {
    Field(String),
    Binary {
        left: Box<LookupValue>,
        operator: BinOper,
        right: Box<LookupValue>,
    },
    Negate(Box<FieldExpression>),
    Not(Box<FieldExpression>),
}

/// Refer to a field on the current query's model, using Rust field names.
/// Related paths and transforms work too: `F("author__age")` or
/// `F("published__year")`. For example, `.filter(("score__gt", F("minimum") + 2))`.
#[allow(non_snake_case)]
pub fn F(path: impl Into<String>) -> FieldExpression {
    FieldExpression {
        node: ExpressionNode::Field(path.into()),
    }
}

impl FieldExpression {
    fn binary(left: LookupValue, operator: BinOper, right: LookupValue) -> Self {
        Self {
            node: ExpressionNode::Binary {
                left: Box::new(left),
                operator,
                right: Box::new(right),
            },
        }
    }

    /// Raise this expression to a power in PostgreSQL.
    pub fn pow(self, exponent: impl Into<LookupValue>) -> Self {
        Self::binary(self.into(), BinOper::Custom("^"), exponent.into())
    }
}

impl From<FieldExpression> for LookupValue {
    fn from(expression: FieldExpression) -> Self {
        Self::Expression(expression)
    }
}

impl From<&FieldExpression> for LookupValue {
    fn from(expression: &FieldExpression) -> Self {
        Self::Expression(expression.clone())
    }
}

macro_rules! binary_operators {
    ($($trait:ident, $method:ident, $operator:expr);* $(;)?) => {$(
        impl<R: Into<LookupValue>> $trait<R> for FieldExpression {
            type Output = FieldExpression;

            fn $method(self, right: R) -> Self::Output {
                Self::binary(self.into(), $operator, right.into())
            }
        }

        impl<R: Into<LookupValue>> $trait<R> for &FieldExpression {
            type Output = FieldExpression;

            fn $method(self, right: R) -> Self::Output {
                self.clone().$method(right)
            }
        }
    )*};
}

binary_operators! {
    Add, add, BinOper::Add;
    Sub, sub, BinOper::Sub;
    Mul, mul, BinOper::Mul;
    Div, div, BinOper::Div;
    Rem, rem, BinOper::Mod;
    BitAnd, bitand, BinOper::BitAnd;
    BitOr, bitor, BinOper::BitOr;
    BitXor, bitxor, BinOper::Custom("#");
    Shl, shl, BinOper::LShift;
    Shr, shr, BinOper::RShift;
}

macro_rules! reverse_operators {
    ($trait:ident, $method:ident, $operator:expr; $($ty:ty),* $(,)?) => {$(
        impl $trait<FieldExpression> for $ty {
            type Output = FieldExpression;

            fn $method(self, right: FieldExpression) -> Self::Output {
                FieldExpression::binary(self.into(), $operator, right.into())
            }
        }
    )*};
}

macro_rules! reverse_arithmetic {
    ($($trait:ident, $method:ident, $operator:expr);* $(;)?) => {$(
        reverse_operators!($trait, $method, $operator;
            i8, i16, i32, i64, u8, u16, u32, u64, f32, f64, Decimal, BigDecimal);
    )*};
}

reverse_arithmetic! {
    Add, add, BinOper::Add;
    Sub, sub, BinOper::Sub;
    Mul, mul, BinOper::Mul;
    Div, div, BinOper::Div;
    Rem, rem, BinOper::Mod;
}

impl Neg for FieldExpression {
    type Output = Self;

    fn neg(self) -> Self {
        Self {
            node: ExpressionNode::Negate(Box::new(self)),
        }
    }
}

impl Not for FieldExpression {
    type Output = Self;

    fn not(self) -> Self {
        Self {
            node: ExpressionNode::Not(Box::new(self)),
        }
    }
}
