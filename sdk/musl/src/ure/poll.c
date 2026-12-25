/* A program hears of signals during its system calls. One that computes for long without any may call this as often as it likes: only
   every few thousandth time costs more than counting. */
__attribute__((__import_module__("ure_v0"), __import_name__("poll_signals"))) int __ure_import_poll_signals(void);
void ure_poll_signals(void) { static unsigned calls; if (!(++calls & 4095)) __ure_import_poll_signals(); }
