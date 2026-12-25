# todo-cli-rs Feature Verification Map

| Feature | File | Automated in CI |
| --- | --- | --- |
| CLI CRUD & JSON output | [cli-crud.md](cli-crud.md) | Yes (`ubuntu-latest` + `windows-latest`) |
| Persistence & `TODO_CLI_FILE` | [persistence-and-env.md](persistence-and-env.md) | Yes (`ubuntu-latest` + `windows-latest`) |
| Windows Edge-Reveal & Docked Panel | [gui-panel.md](gui-panel.md) | Headless core + Win32 compile/self-test (`windows-latest`) |
| Voice Dictation (Deepgram) | [voice-dictation.md](voice-dictation.md) | WAV + Deepgram JSON + state machine (`ubuntu-latest` + `windows-latest`) |
