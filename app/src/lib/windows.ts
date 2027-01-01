/** What well-known functions of Windows and of the C library do. */

const KNOWN = [
  { note: 'Opens or creates a file or a device.', names: 'CreateFile CreateFile2 OpenFile NtCreateFile NtOpenFile fopen _wfopen' },
  { note: 'Reads from a file or a device.', names: 'ReadFile ReadFileEx NtReadFile fread ReadConsole' },
  { note: 'Writes to a file or a device.', names: 'WriteFile WriteFileEx NtWriteFile fwrite WriteConsole' },
  { note: 'Deletes a file or a folder.', names: 'DeleteFile RemoveDirectory NtDeleteFile remove' },
  { note: 'Copies or moves a file.', names: 'CopyFile CopyFileEx MoveFile MoveFileEx ReplaceFile' },
  { note: 'Looks for files in a folder.', names: 'FindFirstFile FindFirstFileEx FindNextFile' },
  { note: 'Asks for information about a file or a path.', names: 'GetFileAttributes GetFileAttributesEx GetFileSize GetFileSizeEx GetFileType GetFullPathName GetTempPath GetDriveType PathFileExists' },
  { note: 'Opens or creates a key in the registry, where Windows keeps settings.', names: 'RegOpenKey RegOpenKeyEx RegCreateKey RegCreateKeyEx NtOpenKey NtCreateKey' },
  { note: 'Reads from the registry, where Windows keeps settings.', names: 'RegQueryValue RegQueryValueEx RegGetValue RegEnumKey RegEnumKeyEx RegEnumValue' },
  { note: 'Changes the registry, where Windows keeps settings.', names: 'RegSetValue RegSetValueEx RegSetKeyValue RegDeleteKey RegDeleteKeyEx RegDeleteValue' },
  { note: 'Gives back something that was opened and is no longer needed.', names: 'CloseHandle FindClose RegCloseKey NtClose CloseServiceHandle WinHttpCloseHandle InternetCloseHandle DeleteObject fclose closesocket' },
  { note: 'Asks for memory.', names: 'HeapAlloc RtlAllocateHeap LocalAlloc GlobalAlloc VirtualAlloc CoTaskMemAlloc malloc calloc realloc HeapReAlloc' },
  { note: 'Gives memory back.', names: 'HeapFree RtlFreeHeap LocalFree GlobalFree VirtualFree CoTaskMemFree free' },
  { note: 'Gives the memory area that Windows made for this program.', names: 'GetProcessHeap' },
  { note: 'Changes what may be done with a part of memory, for example to run code there.', names: 'VirtualProtect VirtualProtectEx NtProtectVirtualMemory' },
  { note: 'Reads or changes the memory of another program.', names: 'ReadProcessMemory WriteProcessMemory VirtualAllocEx NtReadVirtualMemory NtWriteVirtualMemory' },
  { note: 'Runs code in another program.', names: 'CreateRemoteThread CreateRemoteThreadEx QueueUserAPC NtCreateThreadEx' },
  { note: 'Starts another program or opens a document.', names: 'CreateProcess CreateProcessAsUser ShellExecute ShellExecuteEx WinExec system _wsystem' },
  { note: 'Opens another running program, to ask about it or change it.', names: 'OpenProcess NtOpenProcess' },
  { note: 'Lists the programs that are running.', names: 'CreateToolhelp32Snapshot Process32First Process32Next EnumProcesses' },
  { note: 'Ends a program.', names: 'ExitProcess TerminateProcess exit _exit abort' },
  { note: 'Starts a thread: code that runs at the same time as the rest.', names: 'CreateThread _beginthread _beginthreadex' },
  { note: 'Loads a library, so that its functions can be used.', names: 'LoadLibrary LoadLibraryEx LdrLoadDll' },
  { note: 'Looks for a function in a library by its name. It does not show in the imports.', names: 'GetProcAddress LdrGetProcedureAddress' },
  { note: 'Finds a part of the program, or a library that is already loaded.', names: 'GetModuleHandle GetModuleHandleEx GetModuleFileName' },
  { note: 'Asks why the last call did not work.', names: 'GetLastError' },
  { note: 'Sets the error that is reported.', names: 'SetLastError RtlSetLastWin32Error' },
  { note: 'Waits for some time, or until something has happened.', names: 'Sleep SleepEx WaitForSingleObject WaitForSingleObjectEx WaitForMultipleObjects' },
  { note: 'Makes sure that only one thread works on something at a time.', names: 'EnterCriticalSection InitializeCriticalSection AcquireSRWLockExclusive AcquireSRWLockShared CreateMutex CreateMutexEx' },
  { note: 'Lets other threads work on it again.', names: 'LeaveCriticalSection ReleaseSRWLockExclusive ReleaseSRWLockShared ReleaseMutex' },
  { note: 'Checks whether someone is watching the program with a debugger.', names: 'IsDebuggerPresent CheckRemoteDebuggerPresent' },
  { note: 'Asks for the time.', names: 'GetTickCount GetTickCount64 QueryPerformanceCounter GetSystemTime GetLocalTime GetSystemTimeAsFileTime time' },
  { note: 'Changes text from one way of storing letters to another.', names: 'MultiByteToWideChar WideCharToMultiByte RtlUnicodeStringToAnsiString RtlAnsiStringToUnicodeString' },
  { note: 'Copies bytes in memory.', names: 'memcpy memmove memcpy_s memmove_s RtlMoveMemory' },
  { note: 'Fills memory with one value.', names: 'memset' },
  { note: 'Compares two texts or two parts of memory.', names: 'memcmp strcmp strncmp wcscmp wcsncmp _stricmp _strnicmp _wcsicmp _wcsnicmp lstrcmp lstrcmpi CompareString' },
  { note: 'Copies or joins texts.', names: 'strcpy strcat strncpy wcscpy wcscat wcsncpy lstrcpy lstrcat strcpy_s wcscpy_s strcat_s wcscat_s' },
  { note: 'Counts the letters of a text.', names: 'strlen wcslen lstrlen strnlen wcsnlen' },
  { note: 'Looks for something inside a text.', names: 'strchr strstr strrchr wcschr wcsstr wcsrchr' },
  { note: 'Writes text for the user or into memory.', names: 'printf wprintf sprintf swprintf puts putchar wsprintf fprintf fwprintf' },
  { note: 'Shows a window with a message.', names: 'MessageBox MessageBoxEx' },
  { note: 'Makes or shows a window.', names: 'CreateWindowEx ShowWindow DialogBoxParam CreateDialogParam' },
  { note: 'Sends a message to a window.', names: 'SendMessage PostMessage SendDlgItemMessage' },
  { note: 'Watches keys or the mouse.', names: 'SetWindowsHookEx GetAsyncKeyState GetKeyState GetKeyboardState' },
  { note: 'Talks to another computer.', names: 'socket connect send recv sendto recvfrom WSAStartup WSASend WSARecv getaddrinfo InternetOpen InternetOpenUrl InternetConnect InternetReadFile HttpOpenRequest HttpSendRequest WinHttpOpen WinHttpConnect WinHttpOpenRequest WinHttpSendRequest WinHttpReadData URLDownloadToFile' },
  { note: 'Encrypts, decrypts or makes a check number.', names: 'CryptEncrypt CryptDecrypt CryptCreateHash CryptHashData CryptAcquireContext BCryptEncrypt BCryptDecrypt BCryptHashData CryptProtectData CryptUnprotectData' },
  { note: 'Works with services: programs that Windows runs in the background.', names: 'OpenSCManager OpenService CreateService StartService ControlService DeleteService' },
  { note: 'Asks for or changes the rights of a program.', names: 'OpenProcessToken AdjustTokenPrivileges LookupPrivilegeValue GetTokenInformation' },
  { note: 'Makes an object that another library offers.', names: 'CoCreateInstance CoCreateInstanceEx CoGetClassObject RoGetActivationFactory' },
  { note: 'Checks that nothing has written over the end of a variable on the stack. The compiler adds this.', names: '__security_check_cookie' },
  { note: 'Checks that the function which is called next is allowed. The compiler adds this.', names: '__guard_check_icall_fptr' },
];

const NOTES = new Map(KNOWN.flatMap(({ note, names }) => names.split(' ').map((name) => [name, note] as const)));

/** The note for a function. Windows has many of them twice: for short letters (A) and wide ones (W). */
export function noteOf(name: string): string | undefined {
  const plain = name.replace(/^_o_/, '');
  return NOTES.get(plain) ?? (/[a-z0-9][AW]$/.test(plain) ? NOTES.get(plain.slice(0, -1)) : undefined);
}
