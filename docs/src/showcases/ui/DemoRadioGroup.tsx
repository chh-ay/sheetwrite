/** @jsxImportSource react */
import { Radio } from "@base-ui/react/radio";
import { RadioGroup } from "@base-ui/react/radio-group";
import type { ReactNode } from "react";

interface DemoRadioGroupProps<Value extends string> {
  label: string;
  value: Value;
  onValueChange: (value: Value) => void;
  children: ReactNode;
  className?: string;
}

export function DemoRadioGroup<Value extends string>({
  label,
  value,
  onValueChange,
  children,
  className,
}: DemoRadioGroupProps<Value>) {
  return (
    <RadioGroup
      className={["sheetwrite-scope sheetwrite-segmented", className].filter(Boolean).join(" ")}
      data-width="full"
      aria-label={label}
      value={value}
      onValueChange={onValueChange}
    >
      {children}
    </RadioGroup>
  );
}

interface DemoRadioItemProps<Value extends string> {
  value: Value;
  children: ReactNode;
  className?: string;
}

export function DemoRadioItem<Value extends string>({
  value,
  children,
  className,
}: DemoRadioItemProps<Value>) {
  return (
    <Radio.Root
      className={["sheetwrite-segment", className].filter(Boolean).join(" ")}
      value={value}
    >
      {children}
    </Radio.Root>
  );
}
