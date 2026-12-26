/** @jsxImportSource react */
import { FLAVOURS, type Weather, WEATHERS } from "./summer.js";

/** One drawn scoop stands for so many sold ones. */
const SCOOP = 220;
/** The scoops that a cone has room for. */
const MOST = 18;
/** How much higher each scoop lies than the one under it. */
const STEP = 17;
const SUN_RAYS = 8;

/** The flavours as cones, each as high as its sales, and the weather to choose. */
export function Cones(props: {
  scoops: ReadonlyMap<string, number>;
  weathers: readonly Weather[];
  onWeather: (weather: Weather) => void;
}) {
  const { scoops, weathers, onWeather } = props;
  const sums = FLAVOURS.map(({ name }) => scoops.get(name) ?? 0);
  const total = sums.reduce((all, sum) => all + sum, 0);
  // A very large sum typed into the sheet makes each drawn scoop stand for more.
  const unit = Math.max(SCOOP, Math.max(...sums) / MOST);
  const is_whole = weathers.length === WEATHERS.length;

  return (
    <div className="ice">
      <header>
        {WEATHERS.map((weather) => (
          <button
            aria-pressed={!is_whole && weathers.includes(weather)}
            key={weather}
            onClick={() => onWeather(weather)}
            type="button"
          >
            <Sky weather={weather} />
            {weather}
          </button>
        ))}
        <p>
          <b>{total.toLocaleString("en-US")}</b> scoops{" "}
          {is_whole ? "in one summer" : `on ${weathers.join(" and ").toLowerCase()} days`}
        </p>
      </header>
      <div className="ice__cones">
        {FLAVOURS.map(({ name }, i) => {
          const sum = sums[i] ?? 0;
          return (
            <figure data-flavour={name} key={name}>
              <Cone scoops={sum > 0 ? Math.max(1, Math.round(sum / unit)) : 0} />
              <figcaption>
                <b>{name}</b>
                {sum.toLocaleString("en-US")}
              </figcaption>
            </figure>
          );
        })}
      </div>
    </div>
  );
}

function Cone({ scoops }: { scoops: number }) {
  return (
    <svg aria-hidden="true" preserveAspectRatio="xMidYMax meet" viewBox="0 0 120 424">
      <path className="ice__wafer" d="M34 330L60 416L86 330z" />
      <path className="ice__lines" d="M42 356l30 22M52 389l18-40M38 343l40 28M46 370l30-36" />
      {Array.from({ length: scoops }, (_, i) => {
        const x = 28 + ((i * 7) % 5) - 2;
        const y = 318 - i * STEP;
        return (
          <g className="ice__scoop" key={i} style={{ animationDelay: `${i * 18}ms` }}>
            <path
              d={`M${x} ${y + 10}a32 29 0 0 1 64 0q-4 9-10 3q-6 9-12 1q-6 8-12 0q-6 8-12-1q-7 7-12 0q-4 3-6-3z`}
            />
            <path className="ice__light" d={`M${x + 12} ${y - 4}q6-12 18-11`} />
          </g>
        );
      })}
    </svg>
  );
}

function Sky({ weather }: { weather: Weather }) {
  if (weather === "Sunny") {
    return (
      <svg aria-hidden="true" className="ice__sun" viewBox="0 0 32 32">
        <circle cx={16} cy={16} r={7} />
        {Array.from({ length: SUN_RAYS }, (_, i) => (
          <path d="M16 2v4" key={i} transform={`rotate(${(i * 360) / SUN_RAYS} 16 16)`} />
        ))}
      </svg>
    );
  }
  return (
    <svg aria-hidden="true" className="ice__cloud" data-weather={weather} viewBox="0 0 32 32">
      <path d="M9 21a6 6 0 0 1 1-12a8 8 0 0 1 14 3a5 5 0 0 1 0 9z" />
      {weather === "Rainy" && <path className="ice__rain" d="M11 24l-2 5M17 24l-2 5M23 24l-2 5" />}
    </svg>
  );
}
