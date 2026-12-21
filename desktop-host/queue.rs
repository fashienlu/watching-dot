
// Desktop and browser share the existing operation queue, including conflict checks.
impl Queue {
    pub async fn preview_snapshot(&self, messaging:&wd_messaging_rust::routes::Adapter)->serde_json::Value {
        let entries=*self.backend.as_ref().expect("isolated queue").entries.lock().await;
        let names=["文件服务 C","文件服务 D","消息与通知","转发","影像服务","桌面录屏","事件通知","文件服务"];
        let mut services=Vec::new();
        let mut controls=Vec::new();
        for (i,id) in Service::IDS.into_iter().enumerate() {
            if !matches!(id,"receiver"|"webdav-c"|"webdav-d"|"obs-desktop"){continue}
            let up=if id=="receiver"{!messaging.transfer_paused().await}else{entries[i]};
            controls.push(id);
            services.push(json!({"id":id,"name":names[i],"status":if up{"healthy"}else{"stopped"},
              "label":if up{"运行中"}else{"已停止"},"detail":"隔离预览 · 不操作正式服务"}));
        }
        json!({"services":services,"controls":controls,"operation":self.current().await,"at":now()})
    }
    pub async fn preview_action(self:Arc<Self>,id:&str,action:Action,messaging:wd_messaging_rust::routes::Adapter)
        ->Result<serde_json::Value,StatusCode>{
        if self.backend.is_none()||self.windows_enabled(){return Err(StatusCode::FORBIDDEN)}
        if id=="receiver"{return self.accept_receiver(messaging,action).await.map(|r|json!(r))}
        if !matches!(id,"webdav-c"|"webdav-d"|"obs-desktop"){return Err(StatusCode::NOT_FOUND)}
        let service=Service::parse(id).ok_or(StatusCode::NOT_FOUND)?;
        let up=self.backend.as_ref().unwrap().entries.lock().await[service as usize];
        if matches!(action,Action::Start)==up{return Err(StatusCode::CONFLICT)}
        self.accept(service,action).await.map(|r|json!(r))
    }
}
