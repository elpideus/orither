import { store, useStore } from "../../core/store";

/** The phone whose name and picture are being changed. */
const edited = store<string | null>(null);

export const editLook = (id: string) => edited.set(id);
export const stopEditing = () => edited.set(null);
export const useEdited = () => useStore(edited);
