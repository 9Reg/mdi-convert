# probes/limits-table

`python3 -I -B check.py [SPEC]` reads the tick list, the one sum, the working cases and `render`'s sum of `specs/0001-mdi-to-pdf.md` §8 and exits 1 on a fault (its head lists them). It checks that the table is whole and adds up, not that a number is right.
Run 2026-11-24: 40 rows, 7 lines of the sum, 8081 MiB, 5 working cases, render 2113 MiB, 0 faults. Control: a sum off by one, and a row whose Memory cell names no line, each give a fault.
