//! The pass, its ends and its roundings, on numbers worked out by hand.

use crate::raster::ptc::transform::pass::{Columns, Rows, along_row, high_end, joint, low_end};

/// The pass along one row of `N` coefficients.
fn row<const N: usize>(v: [i64; N]) -> [i64; N] {
    let mut out = [0; N];
    along_row(&v, &mut out);
    out
}

// Every half that can be odd is odd here, in both signs.
const LOW: [i64; 4] = [10, 3, 5, 1];
const HIGH: [i64; 4] = [7, 1, 2, 5];
const LOW_NEGATIVE: [i64; 4] = [-4, 2, 1, -3];
const HIGH_NEGATIVE: [i64; 4] = [-1, -3, 4, -1];

#[test]
fn the_four_samples_around_a_joint() {
    // U = 7 + 1 + h(5) = 11; V = 10 - 3 - h(1) = 6; T = 2 + 5 - h(1) = 6; S = 5 - 1 + h(3) = 6;
    // s = 17; X0 = 34 + h(17) = 43; X1 = 5; X2 = 12; X3 = 0; a = 67; b = 19; c = 10; d = 5.
    assert_eq!(joint(LOW, HIGH), [57, 14, 24, 77]);
    // h(-1) = 0, h(-3) = -1, h(2) = 1, h(-9) = -4. U = -4; V = -6 + 1 = -5; T = 3 + 1 = 4;
    // S = 4 + 1 = 5; s = -9; X0 = -22; X1 = 1; X2 = 9; X3 = -1; a = -4; b = -40; c = 1; d = 3.
    assert_eq!(joint(LOW_NEGATIVE, HIGH_NEGATIVE), [-5, -43, -37, -3]);
}

#[test]
fn each_half_of_a_joint_is_rounded_up_at_a_tie() {
    // One coefficient of 1 or -1: the only odd half is the one named, and h(1) = 1, h(-1) = 0.
    let zero = [0; 4];
    let cases = [
        // R.c3 in U: U = 1, T = 1; s = 1, X0 = 2 + 1 = 3, X1 = 1, X2 = 1, X3 = 1.
        (zero, [0, 0, 0, 1], [2, 2, 0, 8]),
        // U = 0, T = -1: X2 = -1, X3 = -1; a = -2, b = 2, c = -1, d = 2.
        (zero, [0, 0, 0, -1], [-1, 0, 4, -3]),
        // L.c3 in V: V = -1, S = -1; s = -1, X0 = -2 + 0, X1 = 1, X2 = -1, X3 = 1.
        ([0, 0, 0, 1], zero, [-7, 1, -1, -1]),
        // V = 0, S = 1: X2 = 1, X3 = -1; a = 2, b = -2, c = -1, d = 2.
        ([0, 0, 0, -1], zero, [3, -4, 0, 1]),
        // R.c1 in T: U = 1, T = -1; s = 1, X0 = 3, X1 = 1, X2 = -1, X3 = -1.
        (zero, [0, 1, 0, 0], [0, 2, 8, 2]),
        // U = -1, T = 0; s = -1, X0 = -2, X1 = -1; a = b = -2, c = -2, d = -1.
        (zero, [0, -1, 0, 0], [0, -1, -3, -4]),
        // L.c1 in S: V = -1, S = 1; s = -1, X0 = -2, X1 = 1, X2 = 1, X3 = -1; c = 1, d = 3.
        ([0, 1, 0, 0], zero, [-1, -7, -1, 1]),
        // V = 1, S = 0; s = 1, X0 = 3, X1 = -1; c = -2, d = -1.
        ([0, -1, 0, 0], zero, [5, 4, 2, 1]),
        // s alone: U = 1, X0 = 2 + h(1) = 3, X1 = 1; and U = -1, X0 = -2 + h(-1) = -2, X1 = -1.
        (zero, [1, 0, 0, 0], [1, 2, 4, 5]),
        (zero, [-1, 0, 0, 0], [0, -1, -3, -4]),
        // c2 has no half.
        (zero, [0, 0, 1, 0], [1, 0, -4, 3]),
        ([0, 0, 1, 0], zero, [3, -4, 0, 1]),
    ];
    for (low, high, samples) in cases {
        assert_eq!(joint(low, high), samples, "{low:?} {high:?}");
    }
}

#[test]
fn the_two_samples_at_each_end() {
    // U = 7 + 1 + 3 = 11, T = 2 + 5 - 1 = 6; U = -1 - 3 + 0 = -4, T = 4 - 1 + 1 = 4.
    assert_eq!(low_end(HIGH), [79, 31]);
    assert_eq!(low_end(HIGH_NEGATIVE), [-4, -36]);
    // U = 10 - 3 - 1 = 6, T = 5 - 1 + 2 = 6; U = -4 - 2 + 1 = -5, T = 1 + 3 + 1 = 5.
    assert_eq!(high_end(LOW), [54, 6]);
    assert_eq!(high_end(LOW_NEGATIVE), [-5, -45]);
}

#[test]
fn a_row_of_one_block_has_both_ends() {
    // Low end of (7, 1, 2, 5) as above; high end: U = 7 - 1 - 3 = 3, T = 2 - 5 + 1 = -2.
    assert_eq!(row(HIGH), [79, 31, 7, 23]);
}

#[test]
fn a_row_of_two_blocks_has_a_joint_between_the_ends() {
    // Low end of (10, 3, 5, 1): U = 10 + 3 + 1 = 14, T = 5 + 1 - 2 = 4.
    assert_eq!(
        row([10, 3, 5, 1, 7, 1, 2, 5]),
        [86, 54, 57, 14, 24, 77, 7, 23]
    );
}

#[test]
fn a_row_of_three_blocks_joins_each_to_the_next() {
    // The second joint: U = 10 + 3 + h(1) = 14; V = 7 - 1 - h(5) = 3; T = 5 + 1 - h(3) = 4;
    // S = 2 - 5 + h(1) = -2; s = 17; X0 = 43; X1 = 11; X2 = 2; X3 = 6; a = 47; b = 39; c = 28;
    // d = -1.
    assert_eq!(
        row([10, 3, 5, 1, 7, 1, 2, 5, 10, 3, 5, 1]),
        [86, 54, 57, 14, 24, 77, 19, 40, 38, 75, 54, 6]
    );
}

#[test]
fn an_empty_row_gives_nothing() {
    assert_eq!(row([]), []);
}

/// Two columns of blocks, the pass along the columns: the same numbers as along a row.
#[test]
fn the_pass_along_the_columns_gives_the_rows_from_the_last_to_the_first() {
    /// Rows of two columns; the second column is `column` negated or not.
    fn blocks(first: [i64; 4], second: [i64; 4]) -> Rows {
        let mut rows = Rows::new(2);
        for ((row, a), b) in rows.rows_mut().iter_mut().zip(first).zip(second) {
            row.copy_from_slice(&[a, b]);
        }
        rows
    }
    let take = |rows: &mut dyn Iterator<Item = &[i64]>| -> Vec<Vec<i64>> {
        rows.map(<[i64]>::to_vec).collect()
    };
    let mut columns = Columns::new(2);
    // The plane's last block: (7, 1, 2, 5), and (-1, -3, 4, -1), whose high end is U = -1 + 3 - 0 =
    // 2, T = 4 + 1 - 1 = 4: 26, -6.
    let mut given = blocks(HIGH, HIGH_NEGATIVE);
    let rows = take(&mut columns.push(&mut given));
    assert_eq!(rows, [[23, -6], [7, 26]]);
    // Its neighbour below, written over what `push` left.
    given = blocks(LOW, LOW_NEGATIVE);
    let rows = take(&mut columns.push(&mut given));
    assert_eq!(rows, [[77, -3], [24, -37], [14, -43], [57, -5]]);
    // The plane's first block: low ends of (10, 3, 5, 1), and of (-4, 2, 1, -3): U = -4 + 2 - 1 =
    // -3, T = 1 - 3 - 1 = -3: -27, -3.
    let rows = take(&mut columns.finish());
    assert_eq!(rows, [[54, -3], [86, -27]]);
}
