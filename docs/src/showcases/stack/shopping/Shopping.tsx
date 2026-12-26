/** @jsxImportSource react */
import { initSheetwrite, type Theme } from "@sheetwrite/core";
import { useEffect, useRef, useState } from "react";

import { PageServer, SharedSheet } from "../../shared-sheet.js";
import { Goods } from "./Goods.js";
import {
  dress,
  firstList,
  goTo,
  isSameList,
  openList,
  sendSam,
  setWho,
  THINGS,
  whoHas,
} from "./list.js";

interface People {
  readonly you: SharedSheet;
  readonly sam: SharedSheet;
}

/** What the page shows beside the two sheets; all of it comes from them. */
interface Seen {
  readonly has: readonly string[];
  readonly hasSignal: boolean;
  readonly state: string;
}

const AT_FIRST: Seen = { has: THINGS.map(() => ""), hasSignal: true, state: "" };

export function Shopping({ theme }: { theme?: Partial<Theme> }) {
  const yours = useRef<HTMLElement>(null);
  const his = useRef<HTMLElement>(null);
  const [people, setPeople] = useState<People>();
  const [seen, setSeen] = useState(AT_FIRST);

  // Each of the two has an own sheet, and one server keeps both in step.
  useEffect(() => {
    if (!yours.current || !his.current) return;
    const [yourHost, hisHost] = [yours.current, his.current];
    let shoppers: People | undefined;
    const look = () => shoppers && setSeen((before) => see(shoppers!) ?? before);
    const opened = initSheetwrite().then(async () => {
      const server = new PageServer(firstList);
      const open = (author: string, host: HTMLElement) =>
        SharedSheet.open({ server, author, openGrid: openList(host, look), onState: look });
      const [you, sam] = await Promise.all([open("you", yourHost), open("sam", hisHost)]);
      return { you, sam };
    });
    let sendHome = () => {};
    void opened.then((both) => {
      shoppers = both;
      setPeople(both);
      look();
      sendHome = sendSam(hisHost, () => both.sam.grid);
    });
    return () => {
      void opened.then(({ you, sam }) => {
        sendHome();
        you.destroy();
        sam.destroy();
      });
    };
  }, []);

  // The columns fill each sheet, also after the window or the site's colours have changed.
  useEffect(() => {
    if (!people || !yours.current || !his.current) return;
    const [yourHost, hisHost] = [yours.current, his.current];
    const observer = new ResizeObserver(() => {
      if (people.you.grid) dress(people.you.grid, yourHost);
      if (people.sam.grid) dress(people.sam.grid, hisHost);
    });
    observer.observe(yourHost.parentElement ?? yourHost);
    return () => observer.disconnect();
  }, [people, theme]);

  function take(thing: number) {
    const grid = people?.you.grid;
    if (!grid) return;
    setWho(grid, thing, seen.has[thing] === "" ? "You" : null);
    goTo(grid, thing);
  }

  return (
    <div className="shopping">
      <section className="shopping__person" data-who="You">
        <h2>You</h2>
        <main ref={yours} />
      </section>
      <Goods has={seen.has} onTake={take} />
      <section className="shopping__person" data-cut={!seen.hasSignal || undefined} data-who="Sam">
        <h2>Sam</h2>
        <button
          aria-checked={seen.hasSignal}
          onClick={() => people?.sam.setConnected(!seen.hasSignal)}
          role="switch"
          type="button"
        >
          {seen.hasSignal ? "Signal" : "No signal"}
        </button>
        <main ref={his} />
        <p role="status">{seen.state}</p>
      </section>
    </div>
  );
}

/** Nothing while one of the two loads the list again. */
function see({ you, sam }: People): Seen | undefined {
  if (!you.grid || !sam.grid) return;
  const has = whoHas(you.grid);
  if (!sam.isConnected) {
    const state = `Waiting: ${sam.unsentCount} from Sam, ${sam.unseenCount} for him.`;
    return { has, hasSignal: false, state };
  }
  const isSent = you.unsentCount + sam.unsentCount + sam.unseenCount === 0;
  const isSame = isSent && isSameList(you.grid, sam.grid);
  return { has, hasSignal: true, state: isSame ? "Both have the same list." : "On its way." };
}
