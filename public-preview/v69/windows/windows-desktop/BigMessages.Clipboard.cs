using System;
using System.Net;
using System.Collections.Generic;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace WatchingDot;

internal sealed partial class BigMessages
{
    internal static bool ClipboardId(string? value) => value is not null &&
        Regex.IsMatch(value, @"\A[a-f0-9]{64}\z");

    internal static bool ClipboardRetryable(Exception error, CancellationToken ct) =>
        !ct.IsCancellationRequested && (error is TaskCanceledException ||
            error is HttpRequestException { StatusCode: null, HttpRequestError: HttpRequestError.ConnectionError or HttpRequestError.ResponseEnded });

    // An explicit paired device, never the default chat peer. Use the same origin,
    // cookies and CSRF protection as Call, with only a scoped increase in response size.
    internal async Task<JsonElement> ClipboardCallAsync(string device, CancellationToken ct,
        object? body = null, string? session = null, string? after = null)
    {
        if (!Regex.IsMatch(device, @"\A[a-f0-9]{32}\z") ||
            session != null && !ClipboardId(session) ||
            after != null && (body != null || session == null || !ClipboardId(after)))
            throw new InvalidOperationException();
        string route = Admin + "devices/" + device + (session == null ? "/clipboard-sync" : "/clipboard-content");
        if (after != null) route += "?after=" + after;
        using var message = new HttpRequestMessage(body == null ? HttpMethod.Get : HttpMethod.Post, new Uri(Origin, route));
        message.Headers.CacheControl = new CacheControlHeaderValue { NoStore = true };
        if (session != null) message.Headers.Add("X-WD-Clip-Session", session);
        if (body != null)
        {
            var csrf = jar.GetCookies(Origin)["__Host-wd-rust-form"]?.Value;
            if (csrf == null || !Regex.IsMatch(csrf, @"\A[A-Za-z0-9_-]{40,60}\z"))
                throw new InvalidOperationException();
            message.Headers.Add("Origin", Origin.GetLeftPart(UriPartial.Authority));
            message.Headers.Add("X-WD-CSRF", csrf);
            var payload = JsonSerializer.SerializeToUtf8Bytes(body,
                new JsonSerializerOptions { Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping });
            if (payload.Length > 13_340_000) throw new InvalidOperationException();
            message.Content = new ByteArrayContent(payload);
            message.Content.Headers.ContentType = new MediaTypeHeaderValue("application/json");
        }
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
        timeout.CancelAfter(TimeSpan.FromSeconds(15));
        using var response = await client.SendAsync(message, HttpCompletionOption.ResponseHeadersRead, timeout.Token);
        response.EnsureSuccessStatusCode();
        if (body != null && session != null)
        {
            if (response.StatusCode != HttpStatusCode.NoContent) throw new InvalidOperationException();
            if (body is Dictionary<string, string> packet && packet.ContainsKey("sendId"))
            {
                if (!response.Headers.TryGetValues("X-WD-Clip-Receipt", out var values)) throw new InvalidOperationException();
                using var receipt = values.GetEnumerator();
                if (!receipt.MoveNext() || !ClipboardId(receipt.Current) || receipt.MoveNext()) throw new InvalidOperationException();
            }
            return default;
        }
        if (response.StatusCode != HttpStatusCode.OK) throw new InvalidOperationException();
        int limit = session == null ? 4096 : 13_340_000;
        if (response.Content.Headers.ContentLength > limit) throw new InvalidOperationException();
        using var source = await response.Content.ReadAsStreamAsync(timeout.Token);
        using var buffer = new System.IO.MemoryStream();
        byte[] chunk = new byte[32768];
        int n;
        while ((n = await source.ReadAsync(chunk.AsMemory(), timeout.Token)) > 0)
        {
            if (buffer.Length + n > limit) throw new InvalidOperationException();
            buffer.Write(chunk, 0, n);
        }
        return JsonSerializer.Deserialize<JsonElement>(buffer.GetBuffer().AsSpan(0, (int)buffer.Length));
    }
}
