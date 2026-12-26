/** @jsxImportSource react */
import { Bunch } from "./Bunch.js";
import * as shop from "./week.js";

const { NOW } = shop;
/** The line of the prices, in its own units: the highest mean price, and the heights it takes. */
const HIGHEST = 15;
const [LINE_HEIGHT, LOWEST_Y, RISE] = [40, 34, 26];

function lineAt({ prices }: shop.Shop): number {
  const mean = prices.reduce((sum, price) => sum + price, 0) / prices.length;
  return LOWEST_Y - Math.min(1, mean / HIGHEST) * RISE;
}

/** The flowers with their prices on one day of the week, and the days to choose from. */
export function ShopWindow({
  days,
  now,
  at,
  onShow,
  onBringBack,
}: {
  days: readonly shop.Day[] | undefined;
  now: shop.Shop | undefined;
  at: number;
  onShow: (index: number) => void;
  onBringBack: (day: shop.Day) => void;
}) {
  const line = days && now ? [...days, now] : [];
  const shown = line[at];
  const changed = (index: number) => {
    const day = days?.[index];
    return day ? shop.changes(day, days[index - 1]) : [];
  };
  const back = days && now && shop.dayToBringBack(days, at, now);
  const label = shop.labels[at];

  return (
    <section className="flowers">
      <div className="flowers__window">
        {shop.names.map((flower, i) => {
          const price = shown?.prices[i];
          const isLow = price !== undefined && price < (shown?.costs[i] ?? 0);
          const isNew = at < NOW && at > 0 && price !== line[at - 1]?.prices[i];
          return (
            <figure key={flower}>
              <Bunch flower={flower} />
              <figcaption>
                {flower}
                {price !== undefined && (
                  <b data-low={isLow || undefined} data-new={isNew || undefined}>
                    {shop.inDollars(price)}
                  </b>
                )}
              </figcaption>
            </figure>
          );
        })}
      </div>
      <div className="flowers__days">
        <div aria-hidden="true">
          <svg preserveAspectRatio="none" viewBox={`0 0 600 ${LINE_HEIGHT}`}>
            <polyline points={line.map((day, i) => `${i * 100 + 50},${lineAt(day)}`).join(" ")} />
          </svg>
          {line.map((day, i) => {
            const [left, top] = [(i + 0.5) / line.length, lineAt(day) / LINE_HEIGHT];
            return <i key={i} style={{ left: `${left * 100}%`, top: `${top * 100}%` }} />;
          })}
        </div>
        {shop.labels.map(({ name, author = "Today" }, i) => {
          const count = changed(i).length;
          return (
            <button
              aria-pressed={i === at}
              disabled={line[i] === undefined}
              key={name}
              onClick={() => onShow(i)}
              type="button"
            >
              <b>
                {name.slice(0, 3)}
                <span>{name.slice(3)}</span>
              </b>
              <small>
                {author}
                {count > 0 && <span>{`, ${count} ${count === 1 ? "change" : "changes"}`}</span>}
              </small>
            </button>
          );
        })}
      </div>
      <div className="flowers__says">
        <p role="status">
          <b>{label?.author === undefined ? label?.name : `${label.name}, ${label.author}`}</b>{" "}
          {days && now && shop.says(days, at, now)}
        </p>
        {back && (
          <button onClick={() => onBringBack(back)} type="button">
            Bring back {back.name}'s prices
          </button>
        )}
      </div>
    </section>
  );
}
