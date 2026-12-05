import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Camera, X } from "lucide-react";
import { useEffect, useRef, useState, type ChangeEvent } from "react";

import { ApiError, api, type CurrentUser, type ProfileView } from "../../api/client";
import { Avatar } from "../../components/ui/Avatar";
import { Button } from "../../components/ui/Button";
import { TextAreaField, TextField, charCount } from "../../components/ui/TextField";
import { useToast } from "../../components/ui/Toaster";
import { prepareImage, preloadImageWasm, type CropRect } from "../../lib/imageWasm";
import { meQueryKey, profileQueryKey } from "../auth/session";
import { ImageCropper } from "./ImageCropper";

type Slot = "avatar" | "banner";

/** What to do with each image on save. */
type ImageChange = { kind: "keep" } | { kind: "remove" } | { kind: "replace"; blob: Blob; previewUrl: string };

const SLOTS: Record<Slot, { aspect: number; width: number; height: number; title: string }> = {
  avatar: { aspect: 1, width: 400, height: 400, title: "Edit photo" },
  banner: { aspect: 3, width: 1500, height: 500, title: "Edit header" },
};

const LIMITS = { display_name: 50, bio: 160, location: 30, website: 100 } as const;
type Field = keyof typeof LIMITS;

const ACCEPTED_TYPES = "image/jpeg,image/png,image/webp,image/gif";
const MAX_FILE_BYTES = 10 * 1024 * 1024;

export function EditProfileDialog({ me, onClose }: { me: CurrentUser; onClose: () => void }) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const queryClient = useQueryClient();
  const toast = useToast();
  const profile = me.profile;

  const initial = {
    display_name: profile.display_name,
    bio: profile.bio,
    location: profile.location,
    website: profile.website.replace(/^https:\/\//, ""),
  };
  const [fields, setFields] = useState<Record<Field, string>>(initial);
  const [fieldErrors, setFieldErrors] = useState<Partial<Record<Field, string>>>({});
  const [images, setImages] = useState<Record<Slot, ImageChange>>({ avatar: { kind: "keep" }, banner: { kind: "keep" } });
  const [cropping, setCropping] = useState<{ slot: Slot; file: File; url: string } | null>(null);
  const [applyingCrop, setApplyingCrop] = useState(false);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const fileInputs = { avatar: useRef<HTMLInputElement>(null), banner: useRef<HTMLInputElement>(null) };

  const fieldsChanged = (Object.keys(LIMITS) as Field[]).some((key) => fields[key] !== initial[key]);
  const dirty = fieldsChanged || images.avatar.kind !== "keep" || images.banner.kind !== "keep";
  const overLimit = (Object.keys(LIMITS) as Field[]).some((key) => charCount(fields[key]) > LIMITS[key]);

  // Open as a modal (native focus trap, Esc handling, inert background).
  useEffect(() => {
    dialogRef.current?.showModal();
    void preloadImageWasm().catch(() => undefined);
  }, []);

  // Free preview URLs when they're replaced or the dialog closes.
  useEffect(
    () => () => {
      for (const change of Object.values(images)) if (change.kind === "replace") URL.revokeObjectURL(change.previewUrl);
    },
    [images],
  );

  function requestClose() {
    if (cropping) return closeCropper();
    if (dirty) setConfirmDiscard(true);
    else onClose();
  }

  function pickFile(slot: Slot, event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    event.target.value = ""; // allow picking the same file again
    if (!file) return;
    if (file.size > MAX_FILE_BYTES) return toast("That photo is larger than 10 MB.", "error");
    setCropping({ slot, file, url: URL.createObjectURL(file) });
  }

  function closeCropper() {
    if (cropping) URL.revokeObjectURL(cropping.url);
    setCropping(null);
  }

  async function applyCrop(crop: CropRect) {
    if (!cropping) return;
    const { slot, file } = cropping;
    const size = SLOTS[slot];
    setApplyingCrop(true);
    try {
      const blob = await prepareImage(file, crop, size.width, size.height);
      setImages((current) => ({ ...current, [slot]: { kind: "replace", blob, previewUrl: URL.createObjectURL(blob) } }));
      closeCropper();
    } catch (error) {
      toast(error instanceof Error ? error.message : "That photo couldn't be read.", "error");
    } finally {
      setApplyingCrop(false);
    }
  }

  const save = useMutation({
    mutationFn: async () => {
      let user: CurrentUser | undefined;
      for (const slot of ["avatar", "banner"] as const) {
        const change = images[slot];
        if (change.kind === "replace") user = await api.uploadImage(slot, change.blob);
        if (change.kind === "remove") user = await api.removeImage(slot);
      }
      if (fieldsChanged || !user) user = await api.updateProfile(fields);
      return user;
    },
    onSuccess: (user) => {
      queryClient.setQueryData(meQueryKey, user);
      // Keep counts and relationship; replace the editable fields.
      queryClient.setQueryData<ProfileView>(profileQueryKey(user.profile.username), (old) =>
        old ? { ...old, ...user.profile } : old,
      );
      // Posts show the author's name and photo.
      void queryClient.invalidateQueries({ queryKey: ["posts"] });
      toast("Profile saved", "success");
      onClose();
    },
    onError: (error) => {
      if (error instanceof ApiError && error.code === "validation") setFieldErrors(error.fieldErrors());
      else toast(error instanceof ApiError ? error.message : "Couldn't save your profile.", "error");
    },
  });

  const set = (key: Field) => (event: { target: { value: string } }) => {
    setFields((current) => ({ ...current, [key]: event.target.value }));
    setFieldErrors((current) => ({ ...current, [key]: undefined }));
  };

  const preview = (slot: Slot) => {
    const change = images[slot];
    if (change.kind === "replace") return change.previewUrl;
    if (change.kind === "remove") return null;
    return slot === "avatar" ? profile.avatar_url : profile.banner_url;
  };
  const bannerUrl = preview("banner");

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby="edit-profile-title"
      onCancel={(event) => {
        event.preventDefault(); // Esc: confirm before discarding edits
        requestClose();
      }}
      className="m-0 h-dvh max-h-none w-full max-w-none bg-bg text-fg sm:m-auto sm:h-[min(46rem,92dvh)] sm:max-w-[600px] sm:rounded-lg sm:border sm:border-line"
    >
      {cropping ? (
        <ImageCropper
          src={cropping.url}
          aspect={SLOTS[cropping.slot].aspect}
          round={cropping.slot === "avatar"}
          title={SLOTS[cropping.slot].title}
          applying={applyingCrop}
          onCancel={closeCropper}
          onApply={applyCrop}
        />
      ) : (
        <div className="flex h-full flex-col">
          <header className="flex h-14 shrink-0 items-center gap-2 border-b border-line px-2 pr-4">
            <button type="button" onClick={requestClose} className="icon-btn" aria-label="Close">
              <X className="size-5" strokeWidth={1.8} />
            </button>
            <h2 id="edit-profile-title" className="flex-1 text-[19px] font-semibold tracking-[-0.025em]">
              Edit profile
            </h2>
            <Button
              size="sm"
              onClick={() => save.mutate()}
              loading={save.isPending}
              disabled={!dirty || overLimit || !fields.display_name.trim()}
            >
              Save
            </Button>
          </header>

          <div className="flex-1 overflow-y-auto">
            {/* Header image */}
            <div className="relative aspect-[3/1] bg-surface">
              {bannerUrl && <img src={bannerUrl} alt="" className="size-full object-cover" />}
              <div className="absolute inset-0 flex items-center justify-center gap-2 bg-black/20">
                <ImageButton label="Change header photo" onClick={() => fileInputs.banner.current?.click()}>
                  <Camera className="size-[18px]" strokeWidth={1.8} />
                </ImageButton>
                {bannerUrl && (
                  <ImageButton
                    label="Remove header photo"
                    onClick={() => setImages((c) => ({ ...c, banner: { kind: "remove" } }))}
                  >
                    <X className="size-[18px]" strokeWidth={1.8} />
                  </ImageButton>
                )}
              </div>
            </div>

            {/* Profile photo */}
            <div className="relative -mt-12 ml-4 w-fit sm:ml-6">
              <Avatar user={profile} src={preview("avatar")} className="size-24 rounded-lg border-4 border-bg" />
              <div className="absolute inset-1 flex items-center justify-center rounded-md bg-black/25">
                <ImageButton label="Change profile photo" onClick={() => fileInputs.avatar.current?.click()}>
                  <Camera className="size-[18px]" strokeWidth={1.8} />
                </ImageButton>
              </div>
            </div>
            {preview("avatar") && (
              <button
                type="button"
                className="mt-2 ml-4 text-[13px] font-medium text-muted underline-offset-4 hover:text-danger hover:underline sm:ml-6"
                onClick={() => setImages((c) => ({ ...c, avatar: { kind: "remove" } }))}
              >
                Remove photo
              </button>
            )}

            <input ref={fileInputs.avatar} type="file" accept={ACCEPTED_TYPES} hidden onChange={(e) => pickFile("avatar", e)} />
            <input ref={fileInputs.banner} type="file" accept={ACCEPTED_TYPES} hidden onChange={(e) => pickFile("banner", e)} />

            <div className="px-4 pt-6 pb-6 sm:px-6">
              <TextField label="Name" value={fields.display_name} onChange={set("display_name")} maxChars={LIMITS.display_name} error={fieldErrors.display_name} />
              <TextAreaField label="Bio" value={fields.bio} onChange={set("bio")} maxChars={LIMITS.bio} error={fieldErrors.bio} />
              <TextField label="Location" value={fields.location} onChange={set("location")} maxChars={LIMITS.location} error={fieldErrors.location} />
              <TextField
                label="Website"
                value={fields.website}
                onChange={set("website")}
                maxChars={LIMITS.website}
                error={fieldErrors.website}
                inputMode="url"
                autoCapitalize="none"
                spellCheck={false}
                placeholder="yourwebsite.com"
              />
            </div>
          </div>
        </div>
      )}

      {confirmDiscard && (
        <div className="absolute inset-0 z-10 grid place-items-center bg-overlay p-6">
          <div role="alertdialog" aria-labelledby="discard-title" className="enter w-full max-w-[320px] rounded-lg border border-line bg-elevated p-6">
            <h3 id="discard-title" className="text-[22px] font-semibold tracking-[-0.03em]">
              Discard changes?
            </h3>
            <p className="mt-2 text-[15px] text-muted">Your edits to this profile won't be saved.</p>
            <Button variant="danger" className="mt-6 w-full" onClick={onClose}>
              Discard
            </Button>
            <Button variant="secondary" className="mt-2 w-full" onClick={() => setConfirmDiscard(false)} autoFocus>
              Keep editing
            </Button>
          </div>
        </div>
      )}
    </dialog>
  );
}

function ImageButton({ label, onClick, children }: { label: string; onClick: () => void; children: React.ReactNode }) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={label}
      title={label}
      className="grid size-10 place-items-center rounded-sm bg-[#141413]/75 text-white transition-colors duration-150 hover:bg-[#141413]"
    >
      {children}
    </button>
  );
}
