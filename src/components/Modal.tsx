import * as Dialog from "@radix-ui/react-dialog";
import { X } from "lucide-react";
import type { ReactNode } from "react";
import { cn, IconButton } from "./ui";
import { t } from "../lib/i18n";

interface ModalProps {
  open: boolean;
  onClose: () => void;
  title: string;
  description?: string;
  children: ReactNode;
  footer?: ReactNode;
  width?: string;
  /**
   * `center` (default) for short dialogs. `top` for a large panel whose content loads or changes
   * size (the project sheet): its top stays put and it only grows downwards, instead of being
   * re-centred and jumping up as its content arrives.
   */
  place?: "center" | "top";
}

/** Centered dialog. The only place, with the command palette, where glass is used. */
export function Modal({ open, onClose, title, description, children, footer, width = "w-[640px]", place = "center" }: ModalProps) {
  return (
    <Dialog.Root open={open} onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="scrim anim-fade fixed inset-0 z-40" />
        <Dialog.Content
          // The panel takes the focus, not the close button: no ring or tooltip on a cross the user never aimed at.
          onOpenAutoFocus={(e) => {
            e.preventDefault();
            (e.currentTarget as HTMLElement | null)?.focus();
          }}
          tabIndex={-1}
          className={cn(
            "glass anim-pop fixed left-1/2 z-50 flex max-w-[94vw] -translate-x-1/2 flex-col",
            place === "top" ? "top-[7vh] max-h-[86vh] origin-top" : "top-1/2 max-h-[86vh] -translate-y-1/2",
            "focus:outline-none",
            width,
          )}
        >
          <header className="flex items-start justify-between gap-4 px-5 pt-4 pb-3">
            <div className="min-w-0">
              <Dialog.Title className="display truncate text-lg font-(--title-weight)">{title}</Dialog.Title>
              {description ? (
                <Dialog.Description className="mt-0.5 text-sm text-muted">{description}</Dialog.Description>
              ) : (
                <Dialog.Description className="sr-only">{title}</Dialog.Description>
              )}
            </div>
            <Dialog.Close asChild>
              <IconButton label={t("Fermer")}>
                <X className="size-4" />
              </IconButton>
            </Dialog.Close>
          </header>
          <div className="min-h-0 flex-1 overflow-y-auto px-5 pb-4">{children}</div>
          {footer && <footer className="flex items-center justify-end gap-2 border-t border-line px-5 py-3">{footer}</footer>}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
