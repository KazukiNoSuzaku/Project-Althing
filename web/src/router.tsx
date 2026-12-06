import { createBrowserRouter } from "react-router";

import { AppShell } from "./components/layout/AppShell";
import { GuestOnly, RequireAuth } from "./features/auth/guards";
import { LoginPage } from "./features/auth/LoginPage";
import { SignupPage } from "./features/auth/SignupPage";
import { BookmarksPage } from "./pages/BookmarksPage";
import { ExplorePage } from "./pages/ExplorePage";
import { FollowListPage } from "./pages/FollowListPage";
import { HomePage } from "./pages/HomePage";
import { MessagesPage } from "./pages/MessagesPage";
import { NotFoundPage } from "./pages/NotFoundPage";
import { NotificationsPage } from "./pages/NotificationsPage";
import { PostPage } from "./pages/PostPage";
import { ProfilePage } from "./pages/ProfilePage";
import { SettingsPage } from "./pages/SettingsPage";

export const router = createBrowserRouter([
  {
    path: "/login",
    element: (
      <GuestOnly>
        <LoginPage />
      </GuestOnly>
    ),
  },
  {
    path: "/signup",
    element: (
      <GuestOnly>
        <SignupPage />
      </GuestOnly>
    ),
  },
  {
    element: (
      <RequireAuth>
        <AppShell />
      </RequireAuth>
    ),
    children: [
      { index: true, element: <HomePage /> },
      { path: "explore", element: <ExplorePage /> },
      { path: "notifications", element: <NotificationsPage /> },
      { path: "messages", element: <MessagesPage /> },
      { path: "messages/requests", element: <MessagesPage /> },
      { path: "messages/:conversationId", element: <MessagesPage /> },
      { path: "bookmarks", element: <BookmarksPage /> },
      { path: "settings", element: <SettingsPage /> },
      { path: ":username", element: <ProfilePage /> },
      { path: ":username/post/:postId", element: <PostPage /> },
      { path: ":username/followers", element: <FollowListPage kind="followers" /> },
      { path: ":username/following", element: <FollowListPage kind="following" /> },
      { path: "*", element: <NotFoundPage /> },
    ],
  },
]);
