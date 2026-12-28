using System;
using System.Net.Http;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
namespace WatchingDot;
internal sealed partial class BigMessages {
    internal async Task<JsonElement> ReadReleaseAsync(CancellationToken ct) {
        using var budget=CancellationTokenSource.CreateLinkedTokenSource(ct);budget.CancelAfter(TimeSpan.FromSeconds(7));
        await serial.WaitAsync(budget.Token);
        try {
            using var bootstrap=await client.GetAsync("wd",HttpCompletionOption.ResponseHeadersRead,budget.Token);bootstrap.EnsureSuccessStatusCode();
            using var result=await client.GetAsync("api/release",HttpCompletionOption.ResponseHeadersRead,budget.Token);
            return await Parse(result,budget.Token);
        }finally{serial.Release();}
    }
}
