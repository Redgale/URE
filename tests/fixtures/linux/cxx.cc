// C++ for Linux in URE: exceptions, threads, streams, the file system, clean-up at the end.
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <filesystem>
#include <fstream>
#include <future>
#include <iostream>
#include <locale>
#include <map>
#include <memory>
#include <random>
#include <regex>
#include <sstream>
#include <stdexcept>
#include <string>
#include <thread>
#include <vector>
struct End { const char* name; ~End() { std::cout << "end of " << name << std::endl; } };
static End whole{"the program"};
static thread_local int mine = 7;
struct Base { virtual ~Base() = default; virtual int f() { return 1; } };
struct Derived : Base { int f() override { return 2; } };
int deep(int n) { End e{"a frame"}; if (!n) throw std::out_of_range("deep"); return deep(n - 1) + 1; }
int main() {
  try { deep(2); } catch (const std::logic_error& e) { std::cout << "caught " << e.what() << "\n"; }
  try { (void)std::vector<int>(3).at(5); } catch (const std::exception& e) { std::cout << "at: " << typeid(e).name() << "\n"; }
  try { try { throw 5; } catch (int x) { std::throw_with_nested(std::runtime_error("outer " + std::to_string(x))); } }
  catch (const std::exception& e) { std::cout << e.what(); try { std::rethrow_if_nested(e); } catch (int x) { std::cout << " inner " << x << "\n"; } }
  std::unique_ptr<Base> b = std::make_unique<Derived>();
  std::cout << b->f() << " " << (dynamic_cast<Derived*>(b.get()) != nullptr) << "\n";
  std::atomic<int> sum{0}; std::vector<std::thread> all;
  for (int i = 0; i < 4; i++) all.emplace_back([&, i] { mine += i; sum += mine; });
  for (auto& t : all) t.join();
  std::cout << "threads " << sum << " " << mine << "\n";
  std::mutex m; std::condition_variable c; bool ready = false;
  std::thread t([&] { std::this_thread::sleep_for(std::chrono::milliseconds(20)); std::lock_guard l(m); ready = true; c.notify_one(); });
  { std::unique_lock l(m); c.wait(l, [&] { return ready; }); } t.join();
  auto f = std::async(std::launch::async, []() -> int { throw std::runtime_error("from another thread"); });
  try { (void)f.get(); } catch (const std::exception& e) { std::cout << e.what() << "\n"; }
  namespace fs = std::filesystem;
  auto dir = fs::temp_directory_path() / "cxx-fixture"; fs::remove_all(dir); fs::create_directories(dir / "a/b");
  { std::ofstream(dir / "a/one.txt") << "line 1\nline 2\n"; }
  std::ifstream in(dir / "a/one.txt"); std::string line; int n = 0; while (std::getline(in, line)) n++;
  std::map<std::string, bool> names; for (auto& e : fs::recursive_directory_iterator(dir)) names[e.path().filename()] = e.is_directory();
  for (auto& [k, v] : names) std::cout << k << (v ? "/ " : " ");
  std::cout << n << " lines, " << fs::file_size(dir / "a/one.txt") << " bytes, " << fs::remove_all(dir) << " removed\n";
  std::error_code ec; (void)fs::file_size("/nope", ec); std::cout << ec.message() << "\n";
  std::mt19937 r(1); std::cout << r() << " " << std::regex_replace("a1b22", std::regex("[0-9]+"), "#") << "\n";
  std::ostringstream o; o.precision(3); o << std::hex << 255 << " " << 3.14159; std::cout << o.str() << "\n";
}
