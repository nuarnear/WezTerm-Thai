#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <shobjidl_core.h>
#include <shlobj.h>
#include <shlwapi.h>
#include <atomic>
#include <string>
#include <vector>

// {8E5B3F41-9A2C-4D7E-B613-7F4A2C9D81E2}
static const GUID CLSID_WezTermExplorerCommand = {
    0x8e5b3f41, 0x9a2c, 0x4d7e, {0xb6, 0x13, 0x7f, 0x4a, 0x2c, 0x9d, 0x81, 0xe2}
};

static HINSTANCE g_hInst = nullptr;
static std::atomic<long> g_dllRefs{0};

static std::wstring GetWezTermGuiPath() {
    wchar_t modPath[MAX_PATH * 4] = {};
    DWORD len = GetModuleFileNameW(g_hInst, modPath, static_cast<DWORD>(std::size(modPath)));
    if (len == 0 || len >= std::size(modPath)) {
        return L"C:\\Program Files\\WezTerm\\wezterm-gui.exe";
    }
    std::wstring dir(modPath, len);
    size_t pos = dir.find_last_of(L"\\/");
    if (pos != std::wstring::npos) {
        dir.resize(pos);
    }

    // Check same directory as DLL
    std::wstring candidate = dir + L"\\wezterm-gui.exe";
    if (GetFileAttributesW(candidate.c_str()) != INVALID_FILE_ATTRIBUTES) {
        return candidate;
    }

    // Check parent directory (when DLL lives in <WezTerm>\shell-ext\)
    pos = dir.find_last_of(L"\\/");
    if (pos != std::wstring::npos) {
        candidate = dir.substr(0, pos) + L"\\wezterm-gui.exe";
        if (GetFileAttributesW(candidate.c_str()) != INVALID_FILE_ATTRIBUTES) {
            return candidate;
        }
    }

    return L"C:\\Program Files\\WezTerm\\wezterm-gui.exe";
}

static std::wstring EscapeArgForQuotes(const std::wstring& s) {
    // Double any trailing backslashes so the closing quote isn't escaped by CommandLineToArgvW.
    size_t trailing = 0;
    for (auto it = s.rbegin(); it != s.rend() && *it == L'\\'; ++it) {
        ++trailing;
    }
    std::wstring out = s;
    out.append(trailing, L'\\');
    return out;
}

class WezTermExplorerCommand final : public IExplorerCommand, public IObjectWithSite {
public:
    WezTermExplorerCommand() { g_dllRefs.fetch_add(1, std::memory_order_relaxed); }
    ~WezTermExplorerCommand() {
        if (m_site) {
            m_site->Release();
            m_site = nullptr;
        }
        g_dllRefs.fetch_sub(1, std::memory_order_relaxed);
    }

    // IUnknown
    IFACEMETHODIMP QueryInterface(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        *ppv = nullptr;
        if (IsEqualIID(riid, IID_IUnknown) || IsEqualIID(riid, IID_IExplorerCommand)) {
            *ppv = static_cast<IExplorerCommand*>(this);
        } else if (IsEqualIID(riid, IID_IObjectWithSite)) {
            *ppv = static_cast<IObjectWithSite*>(this);
        } else {
            return E_NOINTERFACE;
        }
        AddRef();
        return S_OK;
    }

    IFACEMETHODIMP_(ULONG) AddRef() override {
        return static_cast<ULONG>(m_refCount.fetch_add(1, std::memory_order_relaxed) + 1);
    }

    IFACEMETHODIMP_(ULONG) Release() override {
        long c = m_refCount.fetch_sub(1, std::memory_order_acq_rel) - 1;
        if (c == 0) {
            delete this;
        }
        return static_cast<ULONG>(c);
    }

    // IObjectWithSite
    IFACEMETHODIMP SetSite(IUnknown* pUnkSite) override {
        if (m_site) {
            m_site->Release();
            m_site = nullptr;
        }
        if (pUnkSite) {
            m_site = pUnkSite;
            m_site->AddRef();
        }
        return S_OK;
    }

    IFACEMETHODIMP GetSite(REFIID riid, void** ppvSite) override {
        if (!ppvSite) return E_POINTER;
        *ppvSite = nullptr;
        if (!m_site) return E_FAIL;
        return m_site->QueryInterface(riid, ppvSite);
    }

    // IExplorerCommand
    IFACEMETHODIMP GetTitle(IShellItemArray*, LPWSTR* ppszName) override {
        return SHStrDupW(L"Open WezTerm", ppszName);
    }

    IFACEMETHODIMP GetIcon(IShellItemArray*, LPWSTR* ppszIcon) override {
        std::wstring icon = GetWezTermGuiPath() + L",0";
        return SHStrDupW(icon.c_str(), ppszIcon);
    }

    IFACEMETHODIMP GetToolTip(IShellItemArray*, LPWSTR* ppszInfotip) override {
        if (ppszInfotip) *ppszInfotip = nullptr;
        return E_NOTIMPL;
    }

    IFACEMETHODIMP GetCanonicalName(GUID* pguidCommandName) override {
        if (!pguidCommandName) return E_POINTER;
        *pguidCommandName = CLSID_WezTermExplorerCommand;
        return S_OK;
    }

    IFACEMETHODIMP GetState(IShellItemArray*, BOOL, EXPCMDSTATE* pCmdState) override {
        if (!pCmdState) return E_POINTER;
        *pCmdState = ECS_ENABLED;
        return S_OK;
    }

    IFACEMETHODIMP Invoke(IShellItemArray* psiItemArray, IBindCtx*) override {
        std::wstring targetDir = ResolveTargetDirectory(psiItemArray);
        std::wstring exePath = GetWezTermGuiPath();

        std::wstring cmdLine = L"\"" + exePath + L"\" start";
        if (!targetDir.empty()) {
            cmdLine += L" --cwd \"" + EscapeArgForQuotes(targetDir) + L"\"";
        }

        std::vector<wchar_t> mutableCmd(cmdLine.begin(), cmdLine.end());
        mutableCmd.push_back(L'\0');

        STARTUPINFOW si{};
        si.cb = sizeof(si);
        PROCESS_INFORMATION pi{};

        BOOL ok = CreateProcessW(
            exePath.c_str(),
            mutableCmd.data(),
            nullptr,
            nullptr,
            FALSE,
            0,
            nullptr,
            targetDir.empty() ? nullptr : targetDir.c_str(),
            &si,
            &pi
        );
        if (ok) {
            CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
            return S_OK;
        }
        return HRESULT_FROM_WIN32(GetLastError());
    }

    IFACEMETHODIMP GetFlags(EXPCMDFLAGS* pFlags) override {
        if (!pFlags) return E_POINTER;
        *pFlags = ECF_DEFAULT;
        return S_OK;
    }

    IFACEMETHODIMP EnumSubCommands(IEnumExplorerCommand** ppEnum) override {
        if (ppEnum) *ppEnum = nullptr;
        return E_NOTIMPL;
    }

private:
    std::wstring ResolveTargetDirectory(IShellItemArray* psiItemArray) const {
        if (psiItemArray) {
            DWORD count = 0;
            if (SUCCEEDED(psiItemArray->GetCount(&count)) && count > 0) {
                IShellItem* item = nullptr;
                if (SUCCEEDED(psiItemArray->GetItemAt(0, &item)) && item) {
                    PWSTR raw = nullptr;
                    HRESULT hr = item->GetDisplayName(SIGDN_FILESYSPATH, &raw);
                    item->Release();
                    if (SUCCEEDED(hr) && raw) {
                        std::wstring path(raw);
                        CoTaskMemFree(raw);
                        DWORD attrs = GetFileAttributesW(path.c_str());
                        if (attrs != INVALID_FILE_ATTRIBUTES && !(attrs & FILE_ATTRIBUTE_DIRECTORY)) {
                            size_t sep = path.find_last_of(L"\\/");
                            if (sep != std::wstring::npos) {
                                path.resize(sep == 2 && path[1] == L':' ? 3 : sep);
                            }
                        }
                        return path;
                    }
                }
            }
        }

        // Fallback via site (Directory\Background)
        if (m_site) {
            IServiceProvider* sp = nullptr;
            if (SUCCEEDED(m_site->QueryInterface(IID_PPV_ARGS(&sp))) && sp) {
                IShellBrowser* browser = nullptr;
                if (SUCCEEDED(sp->QueryService(SID_STopLevelBrowser, IID_PPV_ARGS(&browser))) && browser) {
                    IShellView* view = nullptr;
                    if (SUCCEEDED(browser->QueryActiveShellView(&view)) && view) {
                        IFolderView2* folderView = nullptr;
                        if (SUCCEEDED(view->QueryInterface(IID_PPV_ARGS(&folderView))) && folderView) {
                            IPersistFolder2* persist = nullptr;
                            if (SUCCEEDED(folderView->GetFolder(IID_PPV_ARGS(&persist))) && persist) {
                                PIDLIST_ABSOLUTE pidl = nullptr;
                                if (SUCCEEDED(persist->GetCurFolder(&pidl)) && pidl) {
                                    wchar_t buf[MAX_PATH * 4] = {};
                                    BOOL ok = SHGetPathFromIDListEx(
                                        pidl, buf, static_cast<DWORD>(std::size(buf)), GPFIDL_DEFAULT);
                                    CoTaskMemFree(pidl);
                                    if (ok && buf[0] != L'\0') {
                                        persist->Release();
                                        folderView->Release();
                                        view->Release();
                                        browser->Release();
                                        sp->Release();
                                        return std::wstring(buf);
                                    }
                                }
                                persist->Release();
                            }
                            folderView->Release();
                        }
                        view->Release();
                    }
                    browser->Release();
                }
                sp->Release();
            }
        }
        return L"";
    }

    std::atomic<long> m_refCount{1};
    IUnknown* m_site = nullptr;
};

class WezTermClassFactory final : public IClassFactory {
public:
    WezTermClassFactory() { g_dllRefs.fetch_add(1, std::memory_order_relaxed); }
    ~WezTermClassFactory() { g_dllRefs.fetch_sub(1, std::memory_order_relaxed); }

    IFACEMETHODIMP QueryInterface(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        *ppv = nullptr;
        if (IsEqualIID(riid, IID_IUnknown) || IsEqualIID(riid, IID_IClassFactory)) {
            *ppv = static_cast<IClassFactory*>(this);
            AddRef();
            return S_OK;
        }
        return E_NOINTERFACE;
    }

    IFACEMETHODIMP_(ULONG) AddRef() override {
        return static_cast<ULONG>(m_refCount.fetch_add(1, std::memory_order_relaxed) + 1);
    }

    IFACEMETHODIMP_(ULONG) Release() override {
        long c = m_refCount.fetch_sub(1, std::memory_order_acq_rel) - 1;
        if (c == 0) {
            delete this;
        }
        return static_cast<ULONG>(c);
    }

    IFACEMETHODIMP CreateInstance(IUnknown* pUnkOuter, REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        *ppv = nullptr;
        if (pUnkOuter) return CLASS_E_NOAGGREGATION;
        auto* cmd = new (std::nothrow) WezTermExplorerCommand();
        if (!cmd) return E_OUTOFMEMORY;
        HRESULT hr = cmd->QueryInterface(riid, ppv);
        cmd->Release();
        return hr;
    }

    IFACEMETHODIMP LockServer(BOOL fLock) override {
        if (fLock) {
            g_dllRefs.fetch_add(1, std::memory_order_relaxed);
        } else {
            g_dllRefs.fetch_sub(1, std::memory_order_relaxed);
        }
        return S_OK;
    }

private:
    std::atomic<long> m_refCount{1};
};

BOOL APIENTRY DllMain(HMODULE hModule, DWORD reason, LPVOID) {
    if (reason == DLL_PROCESS_ATTACH) {
        g_hInst = hModule;
        DisableThreadLibraryCalls(hModule);
    }
    return TRUE;
}

STDAPI DllGetClassObject(REFCLSID rclsid, REFIID riid, LPVOID* ppv) {
    if (!ppv) return E_POINTER;
    *ppv = nullptr;
    if (!IsEqualCLSID(rclsid, CLSID_WezTermExplorerCommand)) {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    auto* factory = new (std::nothrow) WezTermClassFactory();
    if (!factory) return E_OUTOFMEMORY;
    HRESULT hr = factory->QueryInterface(riid, ppv);
    factory->Release();
    return hr;
}

STDAPI DllCanUnloadNow(void) {
    return g_dllRefs.load(std::memory_order_acquire) == 0 ? S_OK : S_FALSE;
}
