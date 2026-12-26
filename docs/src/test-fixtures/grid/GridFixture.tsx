import { createGrid, type Grid, type Workbook } from "@sheetwrite/core";
import { createSignal, onCleanup, onMount } from "solid-js";

declare global {
  interface Window {
    __sheetwriteTestGrid?: Grid | undefined;
  }
}

const ROW_COUNT = 60;
const GRID_HOST_STYLE = { height: "400px" };

function orders_workbook(): Workbook {
  return {
    activeSheet: "orders",
    sheets: [
      {
        id: "orders",
        name: "Orders",
        rowCount: ROW_COUNT,
        columns: [
          { key: "order", header: "Order", width: 120 },
          { key: "status", header: "Status", width: 160 },
        ],
      },
      {
        id: "suppliers",
        name: "Suppliers",
        rowCount: 1,
        columns: [{ key: "supplier", header: "Supplier", width: 160 }],
      },
    ],
  };
}

/** `?renderer=worker` paints in a Worker; `?toolbar` and `?tabs` show those bars. */
function start_grid(host: HTMLElement, read_only: boolean): Promise<Grid> {
  const query = new URLSearchParams(location.search);
  return createGrid(host, {
    workbook: orders_workbook(),
    data: {
      rowCount: ROW_COUNT,
      columns: {
        order: Array.from({ length: ROW_COUNT }, (_, row) => `Order ${row + 1}`),
        status: Array.from({ length: ROW_COUNT }, () => "Open"),
      },
    },
    renderer: query.get("renderer") === "worker" ? "worker" : "canvas",
    readOnly: read_only,
    config: { toolbar: query.has("toolbar"), tabs: query.has("tabs") },
  });
}

export function GridFixture() {
  let host: HTMLDivElement | undefined;
  const [read_only, set_read_only] = createSignal(false);

  const create = async () => {
    if (host === undefined) throw new Error("the fixture did not mount");
    window.__sheetwriteTestGrid = await start_grid(host, read_only());
  };
  const destroy = () => {
    window.__sheetwriteTestGrid?.destroy();
    window.__sheetwriteTestGrid = undefined;
  };
  const toggle_read_only = () => {
    window.__sheetwriteTestGrid?.setReadOnly(set_read_only((value) => !value));
  };
  onMount(() => {
    onCleanup(destroy);
    void create();
  });

  return (
    <>
      <button type="button" onClick={destroy}>
        Destroy
      </button>
      <button type="button" onClick={() => void create()}>
        Create
      </button>
      <button type="button" aria-pressed={read_only()} onClick={toggle_read_only}>
        Read-only
      </button>
      <a href="#before">Before the grid</a>
      <div
        ref={(element) => {
          host = element;
        }}
        style={GRID_HOST_STYLE}
      />
      <a href="#after">After the grid</a>
    </>
  );
}
