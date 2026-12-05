import { Bell, Bookmark, Compass, Home, Mail, Settings, type LucideIcon } from "lucide-react";

export interface NavItem {
  to: string;
  label: string;
  icon: LucideIcon;
}

/** Primary destinations. The profile link is added per user in the shell. */
export const NAV_ITEMS: NavItem[] = [
  { to: "/", label: "Home", icon: Home },
  { to: "/explore", label: "Explore", icon: Compass },
  { to: "/notifications", label: "Notifications", icon: Bell },
  { to: "/messages", label: "Messages", icon: Mail },
];

/** In the side navigation only; the phone tab bar has no room for it. */
export const BOOKMARKS_ITEM: NavItem = { to: "/bookmarks", label: "Bookmarks", icon: Bookmark };

export const SETTINGS_ITEM: NavItem = { to: "/settings", label: "Settings", icon: Settings };
