// A window with the usual parts of a GTK program. What happens goes to standard output.
#include <gtk/gtk.h>
#include <stdio.h>
static GtkWidget *window, *entry, *label;
static void say(const char *what, const char *text) { printf("%s %s\n", what, text); fflush(stdout); }
static void pressed(GtkButton *b, gpointer data) { gtk_label_set_text(GTK_LABEL(label), gtk_entry_get_text(GTK_ENTRY(entry))); say("pressed", gtk_entry_get_text(GTK_ENTRY(entry))); }
static void changed(GtkEditable *e, gpointer data) { say("text", gtk_entry_get_text(GTK_ENTRY(e))); }
static void about(GtkMenuItem *i, gpointer data) {
  GtkWidget *d = gtk_message_dialog_new(GTK_WINDOW(window), GTK_DIALOG_MODAL, GTK_MESSAGE_INFO, GTK_BUTTONS_OK, "Grüße aus GTK");
  gtk_window_set_title(GTK_WINDOW(d), "About");
  say("answer", gtk_dialog_run(GTK_DIALOG(d)) == GTK_RESPONSE_OK ? "ok" : "none");
  gtk_widget_destroy(d);
}
static gboolean state(GtkWidget *w, GdkEventWindowState *e, gpointer data) { if (e->changed_mask & GDK_WINDOW_STATE_MAXIMIZED) say("maximized", e->new_window_state & GDK_WINDOW_STATE_MAXIMIZED ? "yes" : "no"); return FALSE; }
static gpointer count(gpointer data) { int n = 0; for (int i = 0; i < 1000; i++) n += i; return GINT_TO_POINTER(n); }
int main(int argc, char **argv) {
  gtk_init(&argc, &argv);
  // Children, threads, settings and pictures work without a window.
  char *out = NULL, *err = NULL; int status = -1; GError *e = NULL;
  if (g_spawn_command_line_sync("sh -c 'echo from a child; echo bad >&2; exit 3'", &out, &err, &status, &e)) printf("child %d %s%s", g_spawn_check_wait_status(status, NULL) ? 0 : status >> 8, out, err); else say("no child", e->message);
  g_clear_error(&e);
  GPid pid; int from; char *cmd[] = { "sh", "-c", "pwd; echo $WHAT", NULL }, *env[] = { "WHAT=set", "PATH=/usr/bin", NULL }, line[100] = "";
  if (g_spawn_async_with_pipes("/usr/share", cmd, env, G_SPAWN_SEARCH_PATH | G_SPAWN_LEAVE_DESCRIPTORS_OPEN, NULL, NULL, &pid, NULL, &from, NULL, &e)) { int n = 0, r; while ((r = read(from, line + n, 99 - n)) > 0) n += r; g_strdelimit(line, "\n", ' '); say("other child", line); } else say("no other child", e->message);
  g_clear_error(&e);
  if (!g_spawn_command_line_async("/no/such/program", &e)) say("missing", g_error_matches(e, G_SPAWN_ERROR, G_SPAWN_ERROR_NOENT) ? "program" : e->message);
  printf("thread %d\n", GPOINTER_TO_INT(g_thread_join(g_thread_new("count", count, NULL))));
  for (int i = 1; i < argc; i++) { g_clear_error(&e); GdkPixbuf *p = gdk_pixbuf_new_from_file(argv[i], &e); if (p) { guchar *c = gdk_pixbuf_get_pixels(p); printf("picture %dx%d %d,%d,%d\n", gdk_pixbuf_get_width(p), gdk_pixbuf_get_height(p), c[0], c[1], c[2]); } else say("no picture", e->message); }
  fflush(stdout);

  window = gtk_window_new(GTK_WINDOW_TOPLEVEL); gtk_window_set_title(GTK_WINDOW(window), "GTK window"); gtk_window_set_default_size(GTK_WINDOW(window), 360, 200);
  GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0), *bar = gtk_menu_bar_new(), *help = gtk_menu_item_new_with_label("Help"), *menu = gtk_menu_new(), *item = gtk_menu_item_new_with_label("About"), *button = gtk_button_new_with_label("Take it");
  gtk_menu_item_set_submenu(GTK_MENU_ITEM(help), menu); gtk_menu_shell_append(GTK_MENU_SHELL(menu), item); gtk_menu_shell_append(GTK_MENU_SHELL(bar), help);
  entry = gtk_entry_new(); label = gtk_label_new("Nothing yet");
  GtkWidget *all[] = { bar, entry, button, label, gtk_image_new_from_icon_name("document-open-symbolic", GTK_ICON_SIZE_DIALOG) };
  for (int i = 0; i < 5; i++) gtk_box_pack_start(GTK_BOX(box), all[i], i == 3, i == 3, 0);
  gtk_container_add(GTK_CONTAINER(window), box);
  g_signal_connect(button, "clicked", G_CALLBACK(pressed), NULL); g_signal_connect(entry, "changed", G_CALLBACK(changed), NULL); g_signal_connect(item, "activate", G_CALLBACK(about), NULL); g_signal_connect(window, "destroy", G_CALLBACK(gtk_main_quit), NULL);
  gtk_widget_show_all(window);
  say("icon", gtk_icon_theme_has_icon(gtk_icon_theme_get_default(), "document-open-symbolic") ? "found" : "missing");
  GtkWidget *parts[] = { help, entry, button }; const char *names[] = { "help", "entry", "button" };
  for (int i = 0; i < 3; i++) { GtkAllocation a; gtk_widget_get_allocation(parts[i], &a); printf("%s at %d,%d\n", names[i], a.x + a.width / 2, a.y + a.height / 2); }
  say("ready", gtk_check_version(3, 24, 0) ? "old" : "3.24");
  gtk_main();
  say("closed", "");
  // A window that draws its own title bar.
  GtkWidget *own = gtk_window_new(GTK_WINDOW_TOPLEVEL), *head = gtk_header_bar_new();
  gtk_header_bar_set_title(GTK_HEADER_BAR(head), "Own bar"); gtk_header_bar_set_show_close_button(GTK_HEADER_BAR(head), TRUE); gtk_window_set_titlebar(GTK_WINDOW(own), head); gtk_window_set_title(GTK_WINDOW(own), "Own bar");
  gtk_container_add(GTK_CONTAINER(own), gtk_label_new("Inside")); gtk_window_set_default_size(GTK_WINDOW(own), 400, 240);
  g_signal_connect(own, "window-state-event", G_CALLBACK(state), NULL); g_signal_connect(own, "destroy", G_CALLBACK(gtk_main_quit), NULL);
  gtk_widget_show_all(own);
  gtk_main();
  return 0;
}
