#ifndef ATK_BRIDGE_H
#define ATK_BRIDGE_H
/* Elsewhere this library tells screen readers about a program's windows, over D-Bus. URE has neither, so it does nothing. GTK calls it at its start. */
#ifdef __cplusplus
extern "C" {
#endif
int atk_bridge_adaptor_init(int *argc, char ***argv);
void atk_bridge_adaptor_cleanup(void);
#ifdef __cplusplus
}
#endif
#endif
