//! Compact storage for lists of equally long rows of numbers (v0.5.0).
//!
//! Tessellated models keep almost all of their data in such lists. As nested [`Value`]s each row
//! of three numbers takes about 144 bytes; a [`NumberTable`] keeps the same numbers in one array.

use crate::Value;

/// Fewest rows the parser stores as a [`NumberTable`]; a shorter list stays a `List`.
pub const MIN_TABLE_ROWS: usize = 16;

/// A list of equally long rows of numbers, all `Real` or all `Integer`, stored in one array.
///
/// It means exactly what the `List` of its rows means: see [`NumberTable::to_rows`].
#[derive(Debug, Clone, PartialEq)]
pub struct NumberTable {
    /// Numbers in each row, at least 1.
    width: usize,
    numbers: Numbers,
}

/// The numbers of a table, row by row; never empty, and a multiple of the row width.
#[derive(Debug, Clone, PartialEq)]
enum Numbers {
    Real(Box<[f64]>),
    Integer(Box<[i32]>),
}

impl NumberTable {
    /// The table of a tabular list: at least one row, each a `List` of the same length of at least
    /// 1, holding only `Real`s or only `Integer`s in the i32 range. `None` for any other list.
    pub fn from_rows(rows: &[Value]) -> Option<NumberTable> {
        let mut builder = TableBuilder::default();
        for row in rows {
            for number in row.as_list()? {
                builder.push(number)?;
            }
            builder.end_row()?;
        }
        builder.finish()
    }

    /// Number of rows, at least 1.
    pub fn len(&self) -> usize {
        let numbers = match &self.numbers {
            Numbers::Real(x) => x.len(),
            Numbers::Integer(x) => x.len(),
        };
        numbers / self.width
    }

    /// Always false: a table has at least one row.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// Numbers in each row, at least 1.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Every number, row by row, if they are `Real`.
    pub fn reals(&self) -> Option<&[f64]> {
        match &self.numbers {
            Numbers::Real(x) => Some(x),
            Numbers::Integer(_) => None,
        }
    }

    /// Every number, row by row, if they are `Integer`.
    pub fn integers(&self) -> Option<&[i32]> {
        match &self.numbers {
            Numbers::Integer(x) => Some(x),
            Numbers::Real(_) => None,
        }
    }

    /// The rows, each a `List`.
    pub fn to_rows(&self) -> Vec<Value> {
        fn rows<T: Copy>(numbers: &[T], width: usize, value: impl Fn(T) -> Value) -> Vec<Value> {
            numbers
                .chunks_exact(width)
                .map(|row| Value::List(row.iter().map(|&x| value(x)).collect()))
                .collect()
        }
        match &self.numbers {
            Numbers::Real(x) => rows(x, self.width, Value::Real),
            Numbers::Integer(x) => rows(x, self.width, |i| Value::Integer(i64::from(i))),
        }
    }

    /// True if `rows` are the rows of this table as lists.
    pub(crate) fn equals_rows(&self, rows: &[Value]) -> bool {
        fn same<T: Copy>(
            numbers: &[T],
            width: usize,
            rows: &[Value],
            equal: impl Fn(&Value, T) -> bool,
        ) -> bool {
            numbers.len() / width == rows.len()
                && numbers.chunks_exact(width).zip(rows).all(|(row, value)| {
                    value.as_list().is_some_and(|items| {
                        items.len() == width && items.iter().zip(row).all(|(v, &x)| equal(v, x))
                    })
                })
        }
        match &self.numbers {
            Numbers::Real(x) => same(
                x,
                self.width,
                rows,
                |v, x| matches!(v, Value::Real(y) if *y == x),
            ),
            Numbers::Integer(x) => same(
                x,
                self.width,
                rows,
                |v, x| matches!(v, Value::Integer(y) if *y == i64::from(x)),
            ),
        }
    }
}

/// Collects the numbers of a list row by row for as long as the list is tabular.
#[derive(Default)]
pub(crate) struct TableBuilder {
    /// Only one of the two is ever filled.
    reals: Vec<f64>,
    integers: Vec<i32>,
    /// Length of the first row; 0 until it ends.
    width: usize,
    rows: usize,
}

impl TableBuilder {
    /// Adds the next number of the current row; `None` if the list is not tabular.
    pub(crate) fn push(&mut self, number: &Value) -> Option<()> {
        match number {
            Value::Real(x) if self.integers.is_empty() => self.reals.push(*x),
            Value::Integer(i) if self.reals.is_empty() => {
                self.integers.push(i32::try_from(*i).ok()?);
            }
            _ => return None,
        }
        Some(())
    }

    /// Ends the current row; `None` if it is empty or not as long as the first.
    pub(crate) fn end_row(&mut self) -> Option<()> {
        let count = self.reals.len() + self.integers.len();
        if self.rows == 0 {
            self.width = count;
        }
        self.rows += 1;
        (count > 0 && count == self.rows * self.width).then_some(())
    }

    /// The table of the rows so far; `None` if there are none.
    pub(crate) fn finish(self) -> Option<NumberTable> {
        if self.rows == 0 {
            return None;
        }
        let numbers = if self.integers.is_empty() {
            Numbers::Real(self.reals.into_boxed_slice())
        } else {
            Numbers::Integer(self.integers.into_boxed_slice())
        };
        Some(NumberTable {
            width: self.width,
            numbers,
        })
    }
}
