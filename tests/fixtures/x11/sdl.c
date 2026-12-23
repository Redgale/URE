/* An ordinary SDL 3 program: a window, a renderer, events. */
#include <SDL3/SDL.h>
#include <SDL3/SDL_main.h>
#include <stdio.h>
int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IOLBF, 0);
    if (!SDL_Init(SDL_INIT_VIDEO | SDL_INIT_EVENTS)) return printf("init: %s\n", SDL_GetError()), 1;
    SDL_Window *w; SDL_Renderer *r;
    if (!SDL_CreateWindowAndRenderer("SDL window", 320, 240, SDL_WINDOW_RESIZABLE, &w, &r)) return printf("window: %s\n", SDL_GetError()), 1;
    SDL_StartTextInput(w);
    printf("%s, %s\n", SDL_GetCurrentVideoDriver(), SDL_GetRendererName(r));
    float x = 20, y = 20; int frames = 0; Uint64 start = SDL_GetTicks();
    for (bool on = true; on;) {
        for (SDL_Event e; SDL_PollEvent(&e);) switch (e.type) {
            case SDL_EVENT_QUIT: puts("quit"); on = false; break;
            case SDL_EVENT_KEY_DOWN: printf("key %s\n", SDL_GetKeyName(e.key.key)); if (e.key.key == SDLK_RIGHT) x += 40; break;
            case SDL_EVENT_MOUSE_BUTTON_DOWN: printf("button %d at %.0f,%.0f\n", e.button.button, e.button.x, e.button.y); break;
            case SDL_EVENT_WINDOW_RESIZED: printf("size %dx%d\n", e.window.data1, e.window.data2); break;
            case SDL_EVENT_TEXT_INPUT: printf("text %s\n", e.text.text); break;
        }
        SDL_SetRenderDrawColor(r, 20, 40, 80, 255); SDL_RenderClear(r);
        SDL_SetRenderDrawColor(r, 255, 200, 0, 255); SDL_RenderFillRect(r, &(SDL_FRect){ x, y, 60, 40 });
        SDL_SetRenderDrawColor(r, 255, 255, 255, 255); SDL_RenderDebugText(r, 100, 120, "Hello from SDL");
        SDL_RenderPresent(r);
        if (++frames == 200) printf("%.0f frames a second\n", 200000.0 / (SDL_GetTicks() - start));
        SDL_Delay(5);
    }
    SDL_Quit();
}
