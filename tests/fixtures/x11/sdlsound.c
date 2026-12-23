// A program for SDL 3 that plays half a second of 440 Hz.
#include <SDL3/SDL.h>
#include <math.h>
#include <stdio.h>
int main(void)
{
    const SDL_AudioSpec want = { SDL_AUDIO_F32, 1, 48000 };
    static float tone[24000];
    if (!SDL_Init(SDL_INIT_AUDIO)) return printf("no sound: %s\n", SDL_GetError()), 1;
    SDL_AudioStream *s = SDL_OpenAudioDeviceStream(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK, &want, NULL, NULL);
    if (!s) return printf("no stream: %s\n", SDL_GetError()), 1;
    for (int i = 0; i < 24000; i++) tone[i] = 0.5f * sinf(i * 2 * (float) M_PI * 440 / 48000);
    SDL_PutAudioStreamData(s, tone, sizeof tone);
    SDL_FlushAudioStream(s);
    SDL_ResumeAudioStreamDevice(s);
    Uint64 start = SDL_GetTicks();
    while (SDL_GetAudioStreamQueued(s) > 0 && SDL_GetTicks() - start < 10000) SDL_Delay(10);
    SDL_Delay(300);
    printf("%s, all played %d\n", SDL_GetCurrentAudioDriver(), SDL_GetAudioStreamQueued(s) == 0);
    SDL_Quit();
    return 0;
}
