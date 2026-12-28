using System;
using System.Threading;
using System.Threading.Tasks;

namespace WatchingDot;

// Notification precondition only. The main-display controller must separately hold user authorization.
// A controller must stop/pause on cancellation and re-check the latest receipt before every action.
internal sealed class ScreenNoticeSession(DesktopSession session,string sid,string task) : IAsyncDisposable
{
    private int revision;
    private bool closed;
    private readonly SemaphoreSlim gate=new(1,1);
    private CancellationTokenSource? lease;
    internal bool Valid => lease is { IsCancellationRequested:false } && !closed;
    internal Task<CancellationToken> BeginAsync(CancellationToken ct) => Change("begin",ct);
    internal Task<CancellationToken> UpdateAsync(CancellationToken ct) => Change("update",ct);
    internal Task EndAsync(string outcome,CancellationToken ct) =>
        outcome is "end" or "fail" or "cancel" ? Change(outcome,ct) : throw new ArgumentException(nameof(outcome));

    private async Task<CancellationToken> Change(string op,CancellationToken ct)
    {
        if(!await gate.WaitAsync(0,ct))throw new InvalidOperationException("Concurrent transition");
        try {
            if(closed||string.IsNullOrWhiteSpace(task)||task.Length>320||(op=="begin")!=(revision==0)||
               (op=="update"&&!Valid))throw new InvalidOperationException("Invalid notice lease");
            lease?.Cancel();
            lease?.Dispose();
            lease=null;
            using var deadline=CancellationTokenSource.CreateLinkedTokenSource(ct);
            deadline.CancelAfter(TimeSpan.FromSeconds(18));
            using var window=new CancellationTokenSource(TimeSpan.FromSeconds(30));
            var start=Environment.TickCount64;
            var p=new Payload("live",sid,revision+1,op,DateTimeOffset.UtcNow.ToUnixTimeSeconds(),
                "正在使用主屏",task,false,-1,"");
            await DesktopNotices.Deliver(session,p,deadline.Token);
            deadline.Token.ThrowIfCancellationRequested();
            revision++;
            if(op is "end" or "cancel" or "fail"){
                closed=true;
                return new CancellationToken(true);
            }
            var remaining=30000-(Environment.TickCount64-start);
            if(remaining<=0||window.IsCancellationRequested)throw new TimeoutException();
            lease=CancellationTokenSource.CreateLinkedTokenSource(ct);
            lease.CancelAfter(TimeSpan.FromMilliseconds(remaining));
            return lease.Token;
        }catch{
            closed=true;
            lease?.Cancel();
            throw;
        }finally{gate.Release();}
    }
    public async ValueTask DisposeAsync(){
        if(revision>0&&!closed)await EndAsync("cancel",CancellationToken.None);
        lease?.Cancel();
        lease?.Dispose();
    }
}
