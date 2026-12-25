/** What a household needs this month. */
export const items = [
  ["Groceries, week 1", "Supermarket", 84.2],
  ["Groceries, week 2", "Supermarket", 91.5],
  ["Groceries, week 3", "Supermarket", 78.9],
  ["Groceries, week 4", "Supermarket", 88],
  ["Bread and rolls", "Bakery", 22.4],
  ["Coffee, 1 kg", "Supermarket", 17.9],
  ["School shoes", "Shoe shop", 49.95],
  ["Winter jacket", "Department store", 89],
  ["Notebooks and pens", "Stationer", 18.6],
  ["Birthday present for Mia", "Toy shop", 30],
  ["Washing powder", "Chemist", 12.75],
  ["Toothpaste, 3 pack", "Chemist", 6.45],
  ["Light bulbs", "Hardware store", 14.2],
  ["Paint for the fence", "Hardware store", 38.5],
  ["Plant pots", "Garden centre", 21],
  ["Cat food", "Pet shop", 26.3],
  ["Cinema tickets", "Cinema", 36],
  ["Haircuts", "Hairdresser", 52],
  ["Bicycle lights", "Bicycle shop", 24.9],
  ["Umbrella", "Department store", 19.5],
].map(([item, shop, price]) => ({ item, shop, price }));

export const budget = 900;

const text = { headerStyle: { font: { bold: true }, alignment: { horizontal: "left" } } } as const;
const number = {
  headerStyle: { font: { bold: true }, alignment: { horizontal: "right" } },
} as const;

/** The widths are proportions: the columns fill the sheet. A phone has no room for the shop. */
export const columns = [
  { key: "item", title: "Item", width: 160, ...text },
  { key: "shop", title: "Shop", width: 110, visible: innerWidth > 700, ...text },
  { key: "price", title: "Price", width: 80, numberFormat: "$#,##0.00", ...number },
] as const;
