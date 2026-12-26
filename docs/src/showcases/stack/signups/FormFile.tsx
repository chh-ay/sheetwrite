/** @jsxImportSource react */
import { fields, leftOutBy, lines, type Step, switches } from "./trip.js";

/** The fields that the sheet takes over. */
const needed: readonly string[] = ["name", "class", "meal"];
const comma = (index: number) => (index < fields.length - 1 ? "," : "");

/** The form's file as it came, without the lines that a step leaves out, and a switch for each step. */
export function FormFile({
  on,
  count,
  onToggle,
}: {
  on: ReadonlySet<Step>;
  count: number | undefined;
  onToggle: (step: Step) => void;
}) {
  const reasons = lines.map((line) => leftOutBy(line, on));
  return (
    <section className="signups">
      <p className="signups__counts" role="status">
        <b>{lines.length}</b> lines from the form, <b>{count ?? "…"}</b> in the sheet
      </p>
      <div className="signups__steps">
        {switches.map(({ step, title }) => {
          const leftOut = reasons.filter((reason) => reason === step).length;
          return (
            <button
              aria-checked={on.has(step)}
              key={step}
              onClick={() => onToggle(step)}
              role="switch"
              type="button"
            >
              <i />
              {title}
              {leftOut > 0 && <span>{leftOut}</span>}
            </button>
          );
        })}
      </div>
      {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- the keyboard scrolls the file. */}
      <div aria-label="signups.csv" className="signups__file" role="region" tabIndex={0}>
        <h2>signups.csv</h2>
        <table>
          <thead>
            <tr>
              {fields.map((field, i) => (
                <th
                  data-field={field}
                  data-needed={needed.includes(field) || undefined}
                  key={field}
                >
                  {field}
                  {comma(i)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {lines.map((line, row) => (
              <tr data-left-out={reasons[row]} key={line.id}>
                {fields.map((field, i) => (
                  <td
                    data-field={field}
                    data-needed={needed.includes(field) || line[field] === "cancelled" || undefined}
                    data-written-out={(field === "meal" && on.has("meals")) || undefined}
                    key={field}
                  >
                    {line[field]}
                    {comma(i)}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}
