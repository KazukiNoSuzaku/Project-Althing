import { Bell, Compass, Home, Mail, Settings, User, type LucideIcon } from "lucide-react";

export interface NavItem {
  to: string;
  label: string;
  icon: LucideIcon;
  /** Shown in the mobile bottom bar (limited space). */
  mobile: boolean;
}

export const NAV_ITEMS: NavItem[] = [
  { to: "/", label: "Home", icon: Home, mobile: true },
  { to: "/explore", label: "Explore", icon: Compass, mobile: true },
  { to: "/notifications", label: "Notifications", icon: Bell, mobile: true },
  { to: "/messages", label: "Messages", icon: Mail, mobile: true },
  // Until accounts exist (Phase 1) the profile link points at a demo handle.
  { to: "/demo", label: "Profile", icon: User, mobile: false },
  { to: "/settings", label: "Settings", icon: Settings, mobile: false },
];
