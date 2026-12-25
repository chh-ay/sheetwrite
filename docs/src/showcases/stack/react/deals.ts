import type { CellChange, CellScalar } from "@sheetwrite/core";
import type { SimpleColumn } from "@sheetwrite/react";

export interface Deal extends Record<string, CellScalar> {
  account: string;
  amount: number;
  region: string;
  stage: string;
}

export const columns: readonly SimpleColumn<Deal>[] = [
  { key: "account", title: "Account", width: 180 },
  { key: "amount", title: "Amount", width: 110, type: "number", numberFormat: "$#,##0" },
  { key: "region", title: "Region", width: 110 },
  { key: "stage", title: "Stage", width: 110 },
];

export const regions = ["All", "Tokyo", "Berlin", "Lima"] as const;
export const stages = ["Lead", "Offer", "Won", "Lost"] as const;

const row = (account: string, amount: number, region: string, stage: string): Deal => ({
  account,
  amount,
  region,
  stage,
});

export const deals: readonly Deal[] = [
  row("Alder Quay", 52_000, "Tokyo", "Offer"),
  row("Beacon Ridge", 18_500, "Berlin", "Lead"),
  row("Cedar Vale", 74_000, "Lima", "Won"),
  row("Dune Harbor", 31_200, "Tokyo", "Lead"),
  row("Elm Street", 12_900, "Berlin", "Lost"),
  row("Fern Valley", 46_300, "Tokyo", "Won"),
  row("Granite Bay", 27_800, "Lima", "Offer"),
  row("Heron Lake", 63_500, "Berlin", "Offer"),
  row("Iris Court", 9_400, "Tokyo", "Lead"),
  row("Juniper Hill", 38_700, "Lima", "Lead"),
  row("Kestrel Point", 21_600, "Berlin", "Won"),
  row("Linden Park", 57_100, "Tokyo", "Offer"),
  row("Marsh Point", 15_300, "Lima", "Lost"),
  row("North Pier", 44_900, "Berlin", "Lead"),
  row("Orchard Bay", 33_800, "Tokyo", "Won"),
  row("Pine Hollow", 26_400, "Lima", "Offer"),
];

const dollars = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  maximumFractionDigits: 0,
});
export const money = (amount: number): string => dollars.format(amount);

/** The deals with the grid's edits in them. */
export function withEdits(
  before: readonly Deal[],
  changes: readonly CellChange[],
): readonly Deal[] {
  const after = [...before];
  for (const { addr, newValue } of changes) {
    const deal = after[addr.row];
    const key = columns[addr.col]?.key;
    if (deal === undefined || key === undefined || newValue.kind !== "literal") continue;

    const { value } = newValue;
    after[addr.row] = {
      ...deal,
      [key]: key === "amount" ? Number(value ?? 0) || 0 : String(value ?? ""),
    };
  }
  return after;
}
