// An ordinary program for FLTK: text from the user, a button, a menu and a message.
#include <FL/Fl.H>
#include <FL/Fl_Window.H>
#include <FL/Fl_Button.H>
#include <FL/Fl_Input.H>
#include <FL/Fl_Menu_Bar.H>
#include <FL/fl_ask.H>
#include <cstdio>
static void hello(Fl_Widget *, void *in) { printf("pressed %s\n", ((Fl_Input *)in)->value()); fflush(stdout); }
static void about(Fl_Widget *, void *) { puts("menu"); fflush(stdout); fl_message("FLTK in URE"); puts("closed"); fflush(stdout); }
int main(int argc, char **argv) {
  Fl_Window w(360, 200, "FLTK window"); Fl_Menu_Bar m(0, 0, 360, 28); m.add("File/About", 0, about); Fl_Input in(80, 50, 200, 28, "Name:"); in.value("Ångström"); Fl_Button b(80, 100, 120, 36, "Say hello"); b.callback(hello, &in); w.end(); w.show(argc, argv); return Fl::run(); }
