/** Gives a sheet its conditional formats, the one that wins first. */
export function setConditionalFormats(
  store: {
    setSheetName(sheet: number, id: string, name: string): unknown;
    changeObjects(changes: string, madeByPeer: boolean): string;
  },
  sheet: number,
  formats: readonly { areas: readonly string[]; condition: object }[],
): void {
  const sheetId = `conditional-${sheet}`;
  store.setSheetName(sheet, sheetId, `Conditional ${sheet}`);

  const changes = formats.map((format, position) => ({
    type: "conditionalFormat",
    sheetId,
    put: { id: `rule-${position}`, priority: position + 1, style: {}, ...format },
  }));
  const answer = store.changeObjects(JSON.stringify(changes), true);
  if (answer.includes('"refused"')) throw new Error(`The engine refused the formats: ${answer}`);
}
