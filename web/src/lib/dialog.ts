/**
 * Opens a `<dialog>` as a modal and focuses its `[data-autofocus]` element.
 *
 * React's `autoFocus` doesn't work inside a dialog that opens in an effect:
 * it focuses on mount, while the dialog is still closed (and nothing in it
 * can take focus), and then `showModal()` focuses the first focusable
 * element, which in a confirmation is the destructive button.
 */
export function openModal(dialog: HTMLDialogElement | null) {
  if (!dialog || dialog.open) return;
  dialog.showModal();
  const target = dialog.querySelector<HTMLElement>("[data-autofocus]");
  if (!target) return;
  target.focus();
  if (target instanceof HTMLTextAreaElement || target instanceof HTMLInputElement) {
    const end = target.value.length;
    target.setSelectionRange?.(end, end);
  }
}
