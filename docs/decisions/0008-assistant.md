# 0008 – The pet's assistant

**Decision:** optional, off by default, two ways to connect: a server with the OpenAI chat protocol, which covers local
runners (Ollama, LM Studio, llama.cpp) and online services, and a program on this PC. Another protocol would be another
`Kind` in `crates/app/src/ai.rs`.

- **Only text comes back.** It is shown as plain text. Nothing in it is run, opened or followed, and the model has no tools.
- **Network:** through `net`, so Tor mode and its kill switch apply. Unencrypted addresses only inside the own network.
- **Keys:** Windows Credential Manager, named after the address. A changed address has no key.
- **Programs:** an absolute path to an `.exe`, no scripts, no network shares, no shell. Arguments come from the settings
  only, the question goes to standard input. Time and output are limited. Not in Tor mode, a program would go around it.
- **What is sent:** the question and a fixed instruction with the pet's name. Page and title only with a switch, shown
  before sending.
