#!/usr/bin/env python3
"""Convert Hugging Face Indian medicines parquet to UTF-8 CSV for the Rust builder."""
import argparse

import pyarrow.parquet as pq


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("parquet")
    parser.add_argument("csv")
    args = parser.parse_args()
    table = pq.read_table(args.parquet)
    table.to_pandas().to_csv(args.csv, index=False, encoding="utf-8")


if __name__ == "__main__":
    main()
