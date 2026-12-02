#!/usr/bin/env python3
"""Convert Hugging Face Indian medicines parquet to UTF-8 CSV for the Rust builder."""
import argparse

import pyarrow.csv as pacsv
import pyarrow.parquet as pq


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("parquet")
    parser.add_argument("csv")
    args = parser.parse_args()
    table = pq.read_table(args.parquet)
    pacsv.write_csv(table, args.csv)


if __name__ == "__main__":
    main()
