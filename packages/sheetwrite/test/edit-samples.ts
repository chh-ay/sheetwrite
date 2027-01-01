import type { Edit } from "#workbook/edit";

// A test of crates/document reads this list as JSON, so its names keep their quotes.
// oxfmt-ignore
export const editSamples = [
  {"action": "enterText", "target": "Data!A1", "text": "5%"},
  {"action": "writeCells", "target": "Data!A1:B2", "values": [[1, "text"], [true, null]]},
  {"action": "writeCells", "target": "Data!A1", "values": {"formula": "=B1*2"}},
  {"action": "writeCells", "target": "Data!A1", "values": {"error": "#N/A"}},
  {"action": "writeCells", "target": "Data!A1", "values": {"text": "=B1"}},
  {"action": "writeCells", "target": "Data!A1", "values": {"block": 0}},
  {"action": "writeCells", "target": "Data!A1", "values": [["1/2", {"text": "007"}]], "parseTexts": true},
  {"action": "writeCells", "target": "Data!A1", "values": [["=B1"]], "parseTexts": {"runFormulas": true}},
  {"action": "clearCells", "target": "Data!A1", "parts": ["content", "styles"]},
  {"action": "setCellStyle", "target": "Data!A1:B2,D:D", "style": {"font": {"bold": true, "underline": "none"}}},
  {"action": "insertCells", "target": "Data!2:2"},
  {"action": "insertCells", "target": "Data!A1", "shift": "down"},
  {"action": "insertCells", "target": "Data!A1", "shift": "right"},
  {"action": "sortRows", "target": "Data!A1:B9", "keys": [
    {"column": "B", "by": {"value": {"customList": ["low", "high"]}}, "isDescending": true},
    {"column": "A", "by": {"value": {}}}
  ], "hasHeaderRow": true}
] satisfies readonly Edit[];
