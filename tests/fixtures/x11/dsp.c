// A program for Linux's older sound interface, OSS, as they are written: settings, a tone of 440 Hz, and how much was heard.
#include <errno.h>
#include <fcntl.h>
#include <math.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/soundcard.h>
#include <sys/stat.h>
#include <unistd.h>
int main(void)
{
    struct stat s;
    audio_buf_info room;
    count_info count;
    int fd = open("/dev/dsp", O_WRONLY), format = AFMT_S16_LE, channels = 2, rate = 44100, parts = 4 << 16 | 12, all, left;
    if (fd < 0) return perror("/dev/dsp"), 1;
    fstat(fd, &s);
    printf("device %d, listening: %s\n", S_ISCHR(s.st_mode) != 0, open("/dev/dsp", O_RDONLY) < 0 ? strerror(errno) : "yes");
    ioctl(fd, SNDCTL_DSP_GETFMTS, &all);
    ioctl(fd, SNDCTL_DSP_SETFRAGMENT, &parts);
    ioctl(fd, SNDCTL_DSP_SETFMT, &format), ioctl(fd, SNDCTL_DSP_CHANNELS, &channels), ioctl(fd, SNDCTL_DSP_SPEED, &rate);
    ioctl(fd, SNDCTL_DSP_GETOSPACE, &room);
    printf("8 and 16 bits %d, format %d, %d channels, %d a second, parts of %d, room for all %d\n", all == (AFMT_U8 | AFMT_S16_LE), format, channels, rate, room.fragsize, room.bytes == room.fragstotal * room.fragsize);
    static short tone[22050][2];
    for (int i = 0; i < 22050; i++) tone[i][0] = tone[i][1] = 16000 * sin(i * 2 * M_PI * 440 / 44100);
    for (size_t at = 0; at < sizeof tone;) { ssize_t n = write(fd, (char *) tone + at, sizeof tone - at); if (n <= 0) return perror("write"), 1; at += n; }
    ioctl(fd, SNDCTL_DSP_GETODELAY, &left);
    ioctl(fd, SNDCTL_DSP_SYNC, 0);
    ioctl(fd, SNDCTL_DSP_GETOPTR, &count);
    printf("some waited %d, heard %d of %zu\n", left > 0, count.bytes, sizeof tone);
    printf("nonsense: %s; not a sound: ", ioctl(fd, _IO('P', 99), 0) < 0 ? strerror(errno) : "taken");
    puts(ioctl(open("/dev/null", O_WRONLY), SNDCTL_DSP_SYNC, 0) < 0 ? strerror(errno) : "taken");
    return 0;
}
