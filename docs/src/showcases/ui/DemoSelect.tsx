/** @jsxImportSource react */
import { Select } from "@base-ui/react/select";

export interface DemoSelectOption {
  label: string;
  value: string;
}

interface DemoSelectProps {
  label: string;
  value: string;
  options: readonly DemoSelectOption[];
  onValueChange: (value: string) => void;
  className?: string;
  disabled?: boolean;
}

export function DemoSelect({
  label,
  value,
  options,
  onValueChange,
  className,
  disabled = false,
}: DemoSelectProps) {
  return (
    <div className={["sw-demo-select", className].filter(Boolean).join(" ")}>
      <Select.Root
        disabled={disabled}
        items={options}
        value={value}
        onValueChange={(next) => {
          if (next !== null) onValueChange(next);
        }}
      >
        <Select.Label className="sw-demo-select__label">{label}</Select.Label>
        <Select.Trigger className="sheetwrite-select">
          <Select.Value />
          {/* Core's chevron is drawn by its class; Base UI's icon would add a glyph of its own. */}
          <span aria-hidden="true" className="sheetwrite-chevron" />
        </Select.Trigger>
        <Select.Portal>
          {/* Open below the field like a menu; Base UI's default lays the list
              over the trigger, which hides the field being changed. */}
          <Select.Positioner
            alignItemWithTrigger={false}
            className="sw-demo-select__positioner"
            sideOffset={4}
          >
            <Select.Popup className="sheetwrite-scope sheetwrite-dropdown sheetwrite-menu">
              <Select.List>
                {options.map((option) => (
                  <Select.Item className="sheetwrite-row" key={option.value} value={option.value}>
                    <Select.ItemText>{option.label}</Select.ItemText>
                  </Select.Item>
                ))}
              </Select.List>
            </Select.Popup>
          </Select.Positioner>
        </Select.Portal>
      </Select.Root>
    </div>
  );
}
