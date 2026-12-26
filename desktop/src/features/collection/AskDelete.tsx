import type { ReactNode } from "react";

import { Button, Dialog } from "../../ui/kit";

/** The question before anything on the phone is deleted. */
export function AskDelete({ open, what, onKeep, onDelete, children }: { open: boolean; what: string; onKeep: () => void; onDelete: () => void; /** What else there is to know. */ children?: ReactNode }) {
  return (
    <Dialog open={open} onClose={onKeep} title={`Delete ${what}?`}>
      <p>This deletes from the phone, and cannot be undone.{children}</p>
      <div className="dialog-actions">
        <Button onClick={onKeep} data-autofocus>
          Keep
        </Button>
        <Button kind="danger" onClick={onDelete}>
          Delete
        </Button>
      </div>
    </Dialog>
  );
}
