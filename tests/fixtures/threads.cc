// Threads in C++: run by tests/browser/toolchain.test.mjs in URE and on this machine.
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <future>
#include <mutex>
#include <stdexcept>
#include <string>
#include <thread>
#include <vector>
struct Loud { std::string s = "new"; int id = 0; ~Loud() { if (id) printf("gone %d %s\n", id, s.c_str()); } };
thread_local Loud loud; thread_local std::string words = "hello"; std::mutex m;
int main() {
  std::vector<std::thread> all; long total = 0; loud.id = 9;
  for (int i = 1; i <= 4; i++) all.emplace_back([i, &total] { loud.id = i; loud.s += std::to_string(i); for (int k = 0; k < 100; k++) { std::lock_guard<std::mutex> l(m); words += 'x'; total += words.size(); if (k % 10 == 0) std::this_thread::sleep_for(std::chrono::microseconds(100)); } });
  for (auto &t : all) t.join();
  std::condition_variable go; std::mutex l; bool ready = false; std::thread late([&] { std::unique_lock<std::mutex> u(l); go.wait(u, [&] { return ready; }); puts("went"); }); { std::lock_guard<std::mutex> g(l); ready = true; } go.notify_all(); late.join();
  // Two threads are inside a catch block at the same time.
  std::string seen[2]; std::vector<std::thread> two; for (int i = 0; i < 2; i++) two.emplace_back([&, i] { try { throw i; } catch (int) { std::this_thread::sleep_for(std::chrono::milliseconds(5 + 5 * i)); try { throw; } catch (int n) { seen[i] = std::to_string(n); } } }); for (auto &t : two) t.join(); printf("%s %s\n", seen[0].c_str(), seen[1].c_str());
  auto f = std::async(std::launch::async, [] { try { throw std::runtime_error("from a thread"); } catch (std::exception &e) { return std::string(e.what()); } });
  std::promise<int> p; std::thread t([&] { p.set_exception(std::make_exception_ptr(std::runtime_error("carried"))); }); try { (void)p.get_future().get(); } catch (std::exception &e) { puts(e.what()); } t.join();
  printf("%ld %s %s\n", total, f.get().c_str(), words.c_str());
}
