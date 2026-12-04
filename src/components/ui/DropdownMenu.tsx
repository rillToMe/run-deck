import type { ReactElement } from "react";
import * as MenuPrimitive from "@radix-ui/react-dropdown-menu";

export interface DropdownMenuItem {
  id: string;
  label: string;
  onSelect: () => void;
  disabled?: boolean;
  destructive?: boolean;
}

export interface DropdownMenuProps {
  trigger: ReactElement;
  label: string;
  items: readonly DropdownMenuItem[];
}

export function DropdownMenu({ trigger, label, items }: DropdownMenuProps) {
  return (
    <MenuPrimitive.Root>
      <MenuPrimitive.Trigger asChild>{trigger}</MenuPrimitive.Trigger>
      <MenuPrimitive.Portal>
        <MenuPrimitive.Content
          className="dd-menu"
          aria-label={label}
          aria-labelledby={undefined}
          align="end"
          sideOffset={6}
          collisionPadding={12}
        >
          {items.map((item) => (
            <MenuPrimitive.Item
              key={item.id}
              className="dd-menu-item"
              disabled={item.disabled}
              data-destructive={item.destructive || undefined}
              onSelect={item.onSelect}
            >
              {item.label}
            </MenuPrimitive.Item>
          ))}
        </MenuPrimitive.Content>
      </MenuPrimitive.Portal>
    </MenuPrimitive.Root>
  );
}
