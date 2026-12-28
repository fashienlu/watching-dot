using System.Diagnostics;
using System.IO.Compression;
using System.Reflection;
using System.Security.Cryptography;
using System.Text.Json;
using System.Text.RegularExpressions;

internal static class Program
{
    private const string Product = "WatchingDotPublic";
    private const string RootMarker = ".watching-dot-public-install-root";
    private const string RootTag = "WATCHING-DOT-PUBLIC-INSTALL-ROOT-V1";
    private const string ActiveFile = "active-version.txt";
    private static readonly Regex Version = new(@"\A\d{1,4}\.\d{1,4}(?:\.\d{1,4})?(?:-[a-z0-9.-]{1,40})?\z");
    private const long MaxBytes = 2L * 1024 * 1024 * 1024;
    private sealed record FileEntry(string Path, long Bytes, string Sha256);
    private sealed record Package(int Schema, string Product, string Version, string Arch, FileEntry[] Files);
    private static readonly JsonSerializerOptions Json = new() { PropertyNameCaseInsensitive = true };

    public static int Main(string[] args)
    {
        try
        {
            if (args.Length > 1) throw new InvalidOperationException("Choose --verify, --install, or --uninstall.");
            string cmd = args.FirstOrDefault() ?? "";
            string root = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), Product);
            if (cmd == "")
            {
                Console.WriteLine("Watching Dot Public Setup - per-user install; no automatic launch or service registration.");
                Console.WriteLine("Applicable runtime license terms: https://aka.ms/WinSDKLicenseURL and https://learn.microsoft.com/windows/apps/windows-app-sdk/");
                Console.WriteLine("Full third-party terms are installed with the application under notices/. By installing you agree to applicable terms.");
                Console.Write("To accept the terms and install the audited package, type INSTALL: ");
                if (Console.ReadLine() != "INSTALL") return 0;
                cmd = "--install";
            }
            using var gate = new Mutex(false, @"Local\WatchingDotPublicSetup.v1");
            bool acquired;
            try { acquired = gate.WaitOne(0); } catch (AbandonedMutexException) { acquired = true; }
            if (!acquired) throw new InvalidOperationException("Another public setup is running.");
            try
            {
                return Run(cmd, root);
            }
            finally { gate.ReleaseMutex(); }
        }
        catch (Exception error) { Console.Error.WriteLine("Setup refused: " + error.Message); return 1; }
    }

    private static int Run(string cmd, string root)
    {
            if (cmd == "--uninstall") { Uninstall(root); return 0; }
            if (cmd is not ("--install" or "--verify")) throw new InvalidOperationException("Unknown command.");
            using Stream payload = Assembly.GetExecutingAssembly().GetManifestResourceStream("WatchingDotPublic.AuditedPayload.zip")
                ?? throw new InvalidOperationException("Missing embedded audited payload.");
            string sha = Assembly.GetExecutingAssembly().GetCustomAttributes<AssemblyMetadataAttribute>()
                .Single(x => x.Key == "AuditedPayloadSha256").Value ?? "";
            if (!Regex.IsMatch(sha, @"\A[0-9a-fA-F]{64}\z") || !EqualHash(sha, SHA256.HashData(payload)))
                throw new InvalidOperationException("Embedded package hash mismatch.");
            payload.Position = 0;
            using var zip = new ZipArchive(payload, ZipArchiveMode.Read, leaveOpen: true);
            Package package = Validate(zip);
            if (cmd == "--verify") { VerifyPayload(zip, package); Console.WriteLine($"Verified {package.Version}; {package.Files.Length} files."); return 0; }
            VerifyPayload(zip, package);
            Install(root, zip, package);
            return 0;
    }

    private static bool EqualHash(string hex, byte[] hash) =>
        Convert.ToHexString(hash).Equals(hex, StringComparison.OrdinalIgnoreCase);

    private static string Relative(string path)
    {
        if (path.Length == 0 || path.Length > 240 || path.Contains('\\') || path.StartsWith('/') || path.EndsWith('/')) throw new InvalidOperationException("Unsafe relative path.");
        foreach (string part in path.Split('/'))
        {
            if (part is "" or "." or ".." || part.Any(c => c < 32 || "<>:\"\\|?*".Contains(c)) ||
                part.EndsWith(' ') || part.EndsWith('.') ||
                Regex.IsMatch(part.Split('.')[0], @"\A(?:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])\z", RegexOptions.IgnoreCase))
                throw new InvalidOperationException("Unsafe relative path.");
        }
        return path.Replace('/', Path.DirectorySeparatorChar);
    }
    private static string Inside(string root, string rel)
    {
        string r = Path.GetFullPath(root).TrimEnd(Path.DirectorySeparatorChar);
        string p = Path.GetFullPath(Path.Combine(r, Relative(rel)));
        if (!p.StartsWith(r + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase)) throw new InvalidOperationException("Path escapes root.");
        return p;
    }
    private static void NoReparse(string path)
    {
        for (string? p = Path.GetFullPath(path); p != null; p = Path.GetDirectoryName(p))
        {
            try { if ((File.GetAttributes(p) & FileAttributes.ReparsePoint) != 0) throw new InvalidOperationException("Reparse point refused."); }
            catch (FileNotFoundException) { }
            catch (DirectoryNotFoundException) { }
        }
    }
    private static Package Validate(ZipArchive zip)
    {
        if (zip.Entries.Count < 4 || zip.Entries.Count > 4100) throw new InvalidOperationException("Unexpected ZIP size.");
        var entries = new Dictionary<string, ZipArchiveEntry>(StringComparer.OrdinalIgnoreCase);
        foreach (var e in zip.Entries)
        {
            Relative(e.FullName);
            if (((e.ExternalAttributes >> 16) & 0xf000) == 0xa000 || (e.ExternalAttributes & (int)FileAttributes.ReparsePoint) != 0 ||
                !entries.TryAdd(e.FullName, e)) throw new InvalidOperationException("Duplicate or link ZIP entry.");
        }
        if (!entries.TryGetValue("package-manifest.json", out var manifest) || manifest.Length > 2 * 1024 * 1024)
            throw new InvalidOperationException("Package manifest missing or too large.");
        using Stream ms = manifest.Open();
        Package m = JsonSerializer.Deserialize<Package>(ms, Json) ?? throw new InvalidOperationException("Manifest not valid.");
        if (m.Schema != 1 || m.Product != Product || m.Arch != "win-x64" || !Version.IsMatch(m.Version) || m.Files.Length is < 3 or > 4000)
            throw new InvalidOperationException("Manifest identity refused.");
        var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        long total = 0;
        foreach (var f in m.Files)
        {
            Relative(f.Path);
            if (!names.Add(f.Path) || f.Bytes < 0 || f.Bytes > MaxBytes ||
                !Regex.IsMatch(f.Sha256, @"\A[0-9A-Fa-f]{64}\z") ||
                !entries.TryGetValue("payload/" + f.Path, out var entry) || entry.Length != f.Bytes)
                throw new InvalidOperationException("Manifest file mismatch.");
            total = checked(total + f.Bytes);
            if (total > MaxBytes) throw new InvalidOperationException("Total payload exceeds bound.");
        }
        if (!new[] { "WatchingDot.exe", "backend/watching-dot.exe", "backend/wd-desktop-host.exe" }.All(names.Contains) ||
            entries.Keys.Count(n => n.StartsWith("payload/", StringComparison.OrdinalIgnoreCase)) != names.Count)
            throw new InvalidOperationException("Incomplete desktop/backend package.");
        foreach (string file in entries.Keys)
            if (!file.StartsWith("payload/", StringComparison.OrdinalIgnoreCase) &&
                file != "package-manifest.json" && file != "Install-WatchingDotPublic.ps1" &&
                file != "Configure-PublicEnrollment.ps1" && file != "README-PUBLIC.md")
                throw new InvalidOperationException("Unexpected ZIP root entry.");
        return m;
    }
    private static byte[] HashBounded(Stream input, long expected, Stream? output = null)
    {
        byte[] buffer = new byte[65536];
        long total = 0;
        using var digest = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        for (int n; (n = input.Read(buffer, 0, buffer.Length)) != 0;)
        {
            total = checked(total + n);
            if (total > expected) throw new InvalidOperationException("Expanded payload length exceeds manifest.");
            digest.AppendData(buffer, 0, n); output?.Write(buffer, 0, n);
        }
        if (total != expected) throw new InvalidOperationException("Expanded payload length mismatch.");
        return digest.GetHashAndReset();
    }
    private static void VerifyPayload(ZipArchive zip, Package m)
    {
        foreach (FileEntry f in m.Files)
        {
            using Stream input = (zip.GetEntry("payload/" + f.Path) ?? throw new InvalidOperationException("Missing payload entry.")).Open();
            if (!EqualHash(f.Sha256, HashBounded(input, f.Bytes))) throw new InvalidOperationException("Payload digest mismatch.");
        }
    }
    private static void RequireOwnedRoot(string root, bool allowCreate)
    {
        NoReparse(root);
        if (!Directory.Exists(root))
        {
            if (!allowCreate) throw new InvalidOperationException("Public package not installed.");
            Directory.CreateDirectory(root);
            using var marker = new FileStream(Path.Combine(root, RootMarker), FileMode.CreateNew);
            using var text = new StreamWriter(marker); text.Write(RootTag);
        }
        string path = Path.Combine(root, RootMarker); NoReparse(path);
        if (!File.Exists(path) || File.ReadAllText(path) != RootTag) throw new InvalidOperationException("Existing directory is not an owned public installation.");
    }
    private static void WritePayload(ZipArchive zip, Package m, string stage)
    {
        foreach (FileEntry f in m.Files)
        {
            string target = Inside(stage, f.Path); NoReparse(target);
            Directory.CreateDirectory(Path.GetDirectoryName(target)!);
            using (Stream input = (zip.GetEntry("payload/" + f.Path) ?? throw new InvalidOperationException("Missing payload entry.")).Open())
            using (var output = new FileStream(target, FileMode.CreateNew)) { if (!EqualHash(f.Sha256, HashBounded(input, f.Bytes, output))) throw new InvalidOperationException("Payload digest mismatch."); }
            using var check = File.OpenRead(target);
            if (check.Length != f.Bytes || !EqualHash(f.Sha256, SHA256.HashData(check))) throw new InvalidOperationException("Copied payload digest mismatch.");
        }
        using Stream manifest = zip.GetEntry("package-manifest.json")!.Open();
        using var copy = new FileStream(Inside(stage, "package-manifest.json"), FileMode.CreateNew); manifest.CopyTo(copy);
    }
    private static void Install(string root, ZipArchive zip, Package m)
    {
        RequireOwnedRoot(root, true);
        string releases = Inside(root, "releases"); NoReparse(releases); Directory.CreateDirectory(releases);
        string release = Inside(releases, m.Version);
        if (Directory.Exists(release) || File.Exists(release)) throw new InvalidOperationException("Immutable version already installed.");
        string stage = Inside(root, ".staging-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(stage);
        try
        {
            WritePayload(zip, m, stage);
            Directory.Move(stage, release);
            string active = Inside(root, ActiveFile); NoReparse(active);
            string next = Inside(root, ".active-" + Guid.NewGuid().ToString("N"));
            using (var f = new FileStream(next, FileMode.CreateNew))
            using (var writer = new StreamWriter(f)) writer.Write(m.Version);
            if (File.Exists(active)) File.Replace(next, active, Inside(root, "active-version-backup-" + Guid.NewGuid().ToString("N") + ".txt"));
            else File.Move(next, active);
            string data = Inside(root, "data"); NoReparse(data); Directory.CreateDirectory(data);
            Console.WriteLine($"Installed {m.Version}. No services started. Launch: {Path.Combine(release, "WatchingDot.exe")}");
        }
        finally { if (Directory.Exists(stage)) { NoReparseTree(stage); Directory.Delete(stage, recursive: true); } }
    }
    private static void NoReparseTree(string root)
    {
        NoReparse(root);
        foreach (string p in Directory.EnumerateFileSystemEntries(root))
        {
            NoReparse(p);
            if (Directory.Exists(p)) NoReparseTree(p);
        }
    }
    private static void ValidateInstalledRelease(string release)
    {
        string manifest = Inside(release, "package-manifest.json");
        NoReparse(manifest);
        if (new FileInfo(manifest).Length > 2 * 1024 * 1024) throw new InvalidOperationException("Existing manifest too large.");
        Package m = JsonSerializer.Deserialize<Package>(File.ReadAllText(manifest), Json) ?? throw new InvalidOperationException("Existing manifest invalid.");
        if (m.Schema != 1 || m.Product != Product || m.Arch != "win-x64" || m.Version != Path.GetFileName(release) || m.Files.Length is < 3 or > 4000)
            throw new InvalidOperationException("Existing release identity mismatch.");
        var expected = new HashSet<string>(StringComparer.OrdinalIgnoreCase) { "package-manifest.json" };
        foreach (FileEntry f in m.Files)
        {
            if (!expected.Add(f.Path) || f.Bytes < 0 || f.Bytes > MaxBytes || !Regex.IsMatch(f.Sha256, @"\A[0-9a-fA-F]{64}\z"))
                throw new InvalidOperationException("Invalid existing release manifest.");
            string target = Inside(release, f.Path); NoReparse(target);
            using var input = File.OpenRead(target);
            if (input.Length != f.Bytes || !EqualHash(f.Sha256, HashBounded(input, f.Bytes)))
                throw new InvalidOperationException("A release file changed; preserve it and refuse removal.");
        }
        foreach (string file in Directory.EnumerateFiles(release, "*", SearchOption.AllDirectories))
            if (!expected.Remove(Path.GetRelativePath(release, file).Replace('\\', '/')))
                throw new InvalidOperationException("Unexpected existing file; preserve it and refuse removal.");
        if (expected.Count != 0) throw new InvalidOperationException("Existing payload incomplete.");
    }

    private static void Uninstall(string root)
    {
        if (!Directory.Exists(root)) { Console.WriteLine("Not installed."); return; }
        RequireOwnedRoot(root, false);
        string releases = Inside(root, "releases"); NoReparse(releases);
        // Refuse active program rather than stop or alter any running process.
        foreach (Process p in Process.GetProcessesByName("WatchingDot").Concat(Process.GetProcessesByName("watching-dot")).Concat(Process.GetProcessesByName("wd-desktop-host")))
        {
            using (p)
            {
                string? path = null;
                try { path = p.MainModule?.FileName; } catch { throw new InvalidOperationException("A Watching Dot process could not be inspected; close it before removing releases."); }
                if (path != null && Path.GetFullPath(path).StartsWith(Path.GetFullPath(releases).TrimEnd('\\') + "\\", StringComparison.OrdinalIgnoreCase))
                    throw new InvalidOperationException("Close the public app before uninstalling.");
            }
        }
        if (Directory.Exists(releases))
        {
            foreach (string entry in Directory.EnumerateFileSystemEntries(releases))
            {
                if (!Directory.Exists(entry) || !Version.IsMatch(Path.GetFileName(entry)) || !File.Exists(Path.Combine(entry, "package-manifest.json")))
                    throw new InvalidOperationException("Unexpected release entry.");
                NoReparseTree(entry);
                ValidateInstalledRelease(entry);
            }
            Directory.Delete(releases, recursive: true);
        }
        string active = Inside(root, ActiveFile); NoReparse(active); if (File.Exists(active)) File.Delete(active);
        Console.WriteLine("Program releases removed. Public owner configuration and data retained.");
    }
}